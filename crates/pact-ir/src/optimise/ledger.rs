//! The proposal ledger's file format, read strictly (D10).
//!
//! Written complete by the foundation; slice S4 owns it afterwards.
//!
//! ```yaml
//! ledger-version: 1                  # required; this build reads 1
//! entries:
//!   - {base: "sha256:…@sha256:…", patch: "sha256:…", load: "chat-peak", outcome: rejected, at: 1200, attempts: 1}
//! ```

use pact_diag::{Diagnostic, Span};
use serde::Deserialize;

use pact_control::Tick;

use super::{LEDGER_DOES_NOT_READ, LEDGER_OUTCOMES, LEDGER_VERSION, Ledger, LedgerEntry};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct File {
    ledger_version: u32,
    #[serde(default)]
    entries: Vec<EntryFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct EntryFile {
    base: String,
    patch: String,
    load: String,
    outcome: String,
    at: u64,
    #[serde(default = "one")]
    attempts: u32,
}

fn one() -> u32 {
    1
}

fn refused(file: &str, what: String) -> Vec<Diagnostic> {
    vec![Diagnostic::error(
        LEDGER_DOES_NOT_READ,
        Span::whole_file(file),
        what,
        "Write it in the ledger format `pact_ir::optimise` describes: kebab-case keys, `ledger-version: 1`, \
         and `entries:` each with `base`, `patch`, `load`, `outcome` (rejected, rolled-back or accepted), `at` \
         and `attempts` (at least 1), and nothing it does not know."
            .to_string(),
    )]
}

pub(super) fn read(text: &str, file: &str) -> Result<Ledger, Vec<Diagnostic>> {
    let value = pact_control::observed::as_json(text, file)?;
    let f: File = serde_json::from_value(value).map_err(|e| refused(file, format!("The ledger in '{file}' does not read: {e}.")))?;
    if f.ledger_version != LEDGER_VERSION {
        return Err(refused(
            file,
            format!("The ledger in '{file}' is written in ledger-version {}, and this `pact` reads ledger-version {LEDGER_VERSION}.", f.ledger_version),
        ));
    }
    let mut entries = Vec::new();
    for e in f.entries {
        if !LEDGER_OUTCOMES.contains(&e.outcome.trim()) {
            return Err(refused(
                file,
                format!("The ledger in '{file}' says a patch was '{}', which is not one of {}.", e.outcome, LEDGER_OUTCOMES.join(", ")),
            ));
        }
        if e.attempts == 0 {
            return Err(refused(file, format!("The ledger in '{file}' says patch '{}' was tried 0 times; an entry is at least one.", e.patch)));
        }
        entries.push(LedgerEntry {
            base: e.base.trim().to_string(),
            patch: e.patch.trim().to_string(),
            load: e.load.trim().to_string(),
            outcome: e.outcome.trim().to_string(),
            at: e.at,
            attempts: e.attempts,
        });
    }
    entries.sort_by(|a, b| (&a.base, &a.patch, &a.load, a.at, &a.outcome).cmp(&(&b.base, &b.patch, &b.load, b.at, &b.outcome)));
    Ok(Ledger { entries })
}

/// The ledger with `outcome` (one of [`LEDGER_OUTCOMES`]) recorded for
/// `(base, patch, load)` at `now`: one more attempt on the latest entry of
/// that key, or a first one. Pure: the ledger given is not changed, and an
/// outcome word not in the list records nothing.
pub(super) fn record(ledger: &Ledger, base: &str, patch: &str, load: &str, outcome: &str, now: Tick) -> Ledger {
    let mut out = ledger.clone();
    if !LEDGER_OUTCOMES.contains(&outcome.trim()) {
        return out;
    }
    let attempts = latest(ledger, base, patch, load).map_or(1, |e| e.attempts.saturating_add(1));
    out.entries.push(LedgerEntry {
        base: base.to_string(),
        patch: patch.to_string(),
        load: load.to_string(),
        outcome: outcome.trim().to_string(),
        at: now,
        attempts,
    });
    out.entries.sort_by(|a, b| (&a.base, &a.patch, &a.load, a.at, &a.outcome).cmp(&(&b.base, &b.patch, &b.load, b.at, &b.outcome)));
    out.entries.dedup();
    out
}

/// The latest entry of `(base, patch, load)`: the last at the latest time,
/// most attempts winning a tie.
fn latest<'l>(ledger: &'l Ledger, base: &str, patch: &str, load: &str) -> Option<&'l LedgerEntry> {
    ledger
        .entries
        .iter()
        .filter(|e| e.base == base && e.patch == patch && e.load == load)
        .max_by(|a, b| (a.at, a.attempts).cmp(&(b.at, b.attempts)))
}

/// Until when the ledger holds `(base, patch, load)` back at `now`: its
/// latest entry was rejected or rolled back at `at`, and `now` is before
/// `at + first × factor^(attempts − 1)`, the wait at most `at-most`
/// (`spec/serving-ir.yaml` `backoff:`). `None`: not held.
pub(super) fn held_until(ledger: &Ledger, base: &str, patch: &str, load: &str, now: Tick) -> Option<Tick> {
    let e = latest(ledger, base, patch, load)?;
    if e.outcome == "accepted" {
        return None;
    }
    let b = crate::ir::backoff()?;
    let first = b.first.as_secs();
    let at_most = b.at_most.as_secs();
    let mut wait = first;
    for _ in 1..e.attempts {
        wait = wait.saturating_mul(u64::from(b.factor));
        if wait >= at_most {
            break;
        }
    }
    let until = e.at.saturating_add(wait.min(at_most));
    (now < until).then_some(until)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = "ledger-version: 1\nentries:\n  - {base: \"sha256:b@sha256:l\", patch: \"sha256:p2\", load: peak, outcome: rolled-back, at: 300, attempts: 2}\n  - {base: \"sha256:b@sha256:l\", patch: \"sha256:p1\", load: peak, outcome: rejected, at: 100}\n";

    /// Mutation, measured: dropping `deny_unknown_fields` from `EntryFile`,
    /// accepting any outcome word, or not sorting the entries each fails
    /// this test.
    #[test]
    fn a_ledger_reads_strictly_and_sorted() {
        let l = read(YAML, "l.yaml").unwrap_or_else(|d| panic!("{d:?}"));
        assert_eq!(l.entries.iter().map(|e| e.patch.as_str()).collect::<Vec<_>>(), vec!["sha256:p1", "sha256:p2"]);
        assert_eq!(l.entries[0].attempts, 1);
        assert_eq!(read(&l.to_json().to_string(), "l.json").unwrap_or_else(|d| panic!("{d:?}")), l, "what it writes reads back equal");
        let unknown = read(&YAML.replace("attempts: 2}", "attempts: 2, why: slow}"), "l.yaml").unwrap_err();
        assert_eq!(unknown[0].rule, LEDGER_DOES_NOT_READ);
        assert!(read(&YAML.replace("rejected", "maybe"), "l.yaml").is_err());
        assert!(read(&YAML.replace("ledger-version: 1", "ledger-version: 2"), "l.yaml").is_err());
        assert!(read(&YAML.replace("attempts: 2", "attempts: 0"), "l.yaml").is_err());
        assert!(read("entries: []\n", "l.yaml").is_err(), "the version is required");
    }

    /// Mutation, measured: not raising the wait by `factor` per attempt, or
    /// keying an entry without its load envelope, each fails this test. The
    /// table says `first: 1h, factor: 2, at-most: 7d`.
    #[test]
    fn a_turned_down_patch_waits_longer_each_time_and_at_most_a_week() {
        let l = record(&Ledger::default(), "b", "p", "unstated", "rejected", 1000);
        assert_eq!(held_until(&l, "b", "p", "unstated", 1000), Some(1000 + 3600));
        assert_eq!(held_until(&l, "b", "p", "unstated", 1000 + 3600), None, "the first wait is over");
        assert_eq!(held_until(&l, "b", "p", "peak", 1000), None, "another load envelope is another key");
        let l2 = record(&l, "b", "p", "unstated", "rolled-back", 9000);
        assert_eq!(l2.entries.len(), 2);
        assert_eq!(l2.entries[1].attempts, 2);
        assert_eq!(held_until(&l2, "b", "p", "unstated", 9000), Some(9000 + 7200), "twice as long");
        let mut many = l2.clone();
        for t in 0..20 {
            many = record(&many, "b", "p", "unstated", "rejected", 10_000 + t);
        }
        assert_eq!(held_until(&many, "b", "p", "unstated", 10_019), Some(10_019 + 7 * 24 * 3600), "at most a week");
        let ok = record(&many, "b", "p", "unstated", "accepted", 20_000);
        assert_eq!(held_until(&ok, "b", "p", "unstated", 20_000), None, "an accepted patch is not held back");
        assert_eq!(record(&l, "b", "p", "unstated", "maybe", 5), l, "an outcome not in the list records nothing");
    }
}
