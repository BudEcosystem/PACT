//! **Decisions and replica behaviour** (docs/101 §4.10, §4.11i; docs/102
//! §6.1 C9): what a `decided:` entry says it weighed, and the replica
//! behaviour the count lane is asked to keep, held to what can happen.
//!
//! Owner: slice S8 (phases 3-4).
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/an-alternative-that-was-chosen` | a value under `decided.<path>.instead-of` is the value the deployment writes at `<path>`: it was not set aside, it was chosen; or two alternatives name one value |
//! | `serving/an-alternative-without-a-reason` | an alternative's `because:` says nothing (blank) — a reviewer is told a value was given up and not why |
//! | `serving/kept-asleep-with-no-way-to-sleep` | `kept-warm: {as: asleep}` on a pool whose engine does not list the verb `memory.release`: nothing can put a member to sleep, so the members kept warm would run |
//! | `serving/sleeps-above-its-floor` | `sleeps-after` on a pool whose `at-least` is not `0` (left out, it is one): a pool goes to zero only when its floor lets it |
//!
//! A value is compared as written: as numbers when both read as numbers
//! (`4` and `4.0` are one value), as words otherwise.
//!
//! # Why it is Rust
//!
//! Each compares two places: an alternative with the line its decision is
//! keyed by, a sleeping pool with its engine's record (through
//! [`capability::lookup`], so a plugin's verb counts) or with its floor.

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

use super::capability::{self, Lookup};
use super::{Catalogue, Merged, at, decide_on, span_of, text_of};

pub const CHOSEN: &str = "serving/an-alternative-that-was-chosen";
pub const NO_REASON: &str = "serving/an-alternative-without-a-reason";
pub const ASLEEP: &str = "serving/kept-asleep-with-no-way-to-sleep";
pub const SLEEPS: &str = "serving/sleeps-above-its-floor";

/// The verb that puts a member to sleep (docs/102 §6.4).
const SLEEP_VERB: &str = "memory.release";

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for m in merged {
        alternatives(m, diags);
        behaviour(cat, m, diags);
    }
}

/// Two written values are one value: as numbers when both are, else as
/// words.
fn same(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.trim() == b.trim(),
    }
}

fn alternatives(m: &Merged, diags: &mut Diagnostics) {
    let Some(decided) = m.node.get("decided").and_then(Node::as_map) else {
        return;
    };
    for (path, entry) in decided {
        let Some(list) = entry.node.get("instead-of").and_then(Node::as_list) else {
            continue;
        };
        let chosen = at(&m.node, path.trim()).and_then(text_of);
        let mut seen: Vec<String> = Vec::new();
        for alt in list {
            let Some(value) = alt.get("value").and_then(text_of) else {
                continue;
            };
            let value_at = span_of(alt, "value").unwrap_or_else(|| alt.span.clone());
            if let Some(chosen) = &chosen
                && same(&value, chosen)
            {
                diags.push(Diagnostic::error(
                    CHOSEN,
                    value_at.clone(),
                    format!(
                        "'{name}' says it chose `{path}` instead of `{value}`, and `{value}` is the value it \
                         writes there. An alternative is a value that was set aside; this one was chosen.",
                        name = m.name
                    ),
                    format!(
                        "Name under `instead-of:` a value that was weighed and not chosen, or take the line \
                         `value: {value}` out."
                    ),
                ));
            } else if seen.iter().any(|s| same(s, &value)) {
                diags.push(Diagnostic::error(
                    CHOSEN,
                    value_at.clone(),
                    format!(
                        "'{name}' names `{value}` twice under `decided.{path}.instead-of`, so one value \
                         is given two reasons.",
                        name = m.name
                    ),
                    "Keep one line for each value set aside, with every reason in its `because:`.".to_string(),
                ));
            }
            seen.push(value.clone());
            let because = alt.get("because").and_then(text_of).unwrap_or_default();
            if alt.get("because").is_some() && because.trim().is_empty() {
                diags.push(Diagnostic::error(
                    NO_REASON,
                    span_of(alt, "because").unwrap_or(value_at),
                    format!(
                        "'{name}' set aside `{value}` for `{path}` and says nothing about why: a reviewer \
                         sees what was given up and not the reason.",
                        name = m.name
                    ),
                    format!("Say why `{value}` lost, in `because:` — what it would have cost or broken."),
                ));
            }
        }
    }
}

fn behaviour(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let d = &m.node;
    let Some(lines) = d.get("replicas").and_then(|r| r.get("pools")).and_then(Node::as_map) else {
        return;
    };
    for (pool, entry) in lines {
        let line = &entry.node;
        let floor = line
            .get("at-least")
            .and_then(text_of)
            .unwrap_or_else(|| "1".to_string());
        if line.get("sleeps-after").is_some() && floor.trim() != "0" {
            diags.push(Diagnostic::error(
                SLEEPS,
                span_of(line, "sleeps-after").unwrap_or_else(|| entry.key_span.clone()),
                format!(
                    "Pool '{pool}' in '{name}' is put to sleep after it idles, and it runs at least {floor} \
                     member{s}, so it never reaches none: `sleeps-after` would change nothing.",
                    name = m.name,
                    s = if floor.trim() == "1" { "" } else { "s" },
                ),
                format!("Write `at-least: 0` for '{pool}', or take `sleeps-after` out."),
            ));
        }
        let asleep = line.get("kept-warm").and_then(|k| k.get("as")).and_then(text_of);
        if asleep.as_deref() != Some("asleep") {
            continue;
        }
        let Some(engine) = d
            .get("pools")
            .and_then(|p| p.get(pool))
            .and_then(|p| p.get("engine"))
            .and_then(text_of)
        else {
            continue;
        };
        let at_line = span_of(line, "kept-warm.as").unwrap_or_else(|| entry.key_span.clone());
        match capability::lookup(cat, &engine, "verbs", SLEEP_VERB) {
            Lookup::Listed(_) | Lookup::NoRecord => {}
            Lookup::NotListed => {
                let basis = cat.engine(&engine).map_or(super::Basis::Exact, super::Basis::of_record);
                diags.push(decide_on(
                    basis,
                    Diagnostic::error(
                        ASLEEP,
                        at_line,
                        format!(
                            "Pool '{pool}' in '{name}' keeps members warm asleep, and its engine '{engine}' \
                             lists no `{SLEEP_VERB}` under `verbs:`, so nothing can put a member to sleep: the \
                             members kept warm would run, and cost what running members cost.",
                            name = m.name
                        ),
                        format!(
                            "Write `as: running`, or run '{pool}' on an engine whose record lists \
                             `{SLEEP_VERB}`."
                        ),
                    ),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_values_are_one_as_numbers_or_as_words() {
        assert!(same("4", "4.0"));
        assert!(same(" paged ", "paged"));
        assert!(!same("4", "5"));
        assert!(!same("paged", "flat"));
    }
}
