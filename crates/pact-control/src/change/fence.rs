//! **One writer and fencing at run time** (docs/102 §8.1, §8.7 rules 1, 3,
//! 5, 9, 12; §15 tests 12 (run-time half) and 28).
//!
//! Every rule is a row of `spec/serving-change.yaml` (`writers:`,
//! `topology:`, `fencing:`); this module only applies them to one write, one
//! op's leases, or a control plane gone quiet.
//!
//! | Rule | Refused when |
//! |---|---|
//! | `serving/a-live-write-to-topology` | an engine verb (not a revision) writes a topology path: `work`, `can-run`, `runs`, `models`, `unit.members` |
//! | `serving/a-write-under-an-older-generation` | the write carries a fence generation below the fence's (or none while a fence is held) |
//! | `serving/two-writers-at-run-time` | the writer is not the one the writer table names for the field (an enabled co-writer of a target is one too: [`second_writers`]) |
//! | `serving/a-lease-without-time-sync` | an op that holds a lease runs where the machines' clocks are not known to agree |
//! | `serving/kv-across-fingerprints` | a kept-state move (`kv.export`/`kv.import`) between two different state fingerprints |
//! | `serving/a-lease-held-elsewhere` | an op's leases cannot all be taken: none is (all or nothing, in unit-id order) |
//!
//! When the control plane is lost, the data plane carries on
//! ([`on_lease_expiry`]): gateways keep their configuration generation and
//! splits, engines keep serving at their counts, and a drained unit whose
//! lease ran out resumes.
//!
//! Owner: slice S6.

// A refusal is data, returned as the plan's signatures say (`Result<_,
// Refusal>`, as `agent::realise` does): boxing it would make every caller
// unbox the one type a plan and a render say "no" with.
#![allow(clippy::result_large_err)]

use pact_loader::serving::resolved::{CoWriterState, ObservedSlice};

use super::classes::ChangeTable;
use super::diff::{EXPORT, IMPORT};
use crate::observed::{Lease, Observed};
use crate::{Refusal, Tick};

pub const LIVE_TOPOLOGY: &str = "serving/a-live-write-to-topology";
pub const OLDER_GENERATION: &str = "serving/a-write-under-an-older-generation";
pub const TWO_WRITERS: &str = "serving/two-writers-at-run-time";
pub const NO_TIME_SYNC: &str = "serving/a-lease-without-time-sync";
pub const KV_ACROSS: &str = "serving/kv-across-fingerprints";
pub const LEASE_HELD: &str = "serving/a-lease-held-elsewhere";

/// One write a piece of PACT (or anything else) asks to make while the
/// deployment serves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Write {
    /// The field path it writes.
    pub path: String,
    /// Who writes: `revision`, `count-lane`, `tuner-lane`, `engine-agent`,
    /// or a target's own controller by name.
    pub writer: String,
    /// The fence generation it is written under.
    pub generation: Option<u64>,
    /// The engine verb that makes it, when it is a verb and not a revision.
    pub verb: Option<String>,
    /// How `decided:` says the field is chosen (`tuned`), when it says.
    pub how: Option<String>,
    /// Whether the op holds a lease while it runs.
    pub leased: bool,
    /// For a kept-state move: the state fingerprints it moves from and to.
    pub state: Option<(String, String)>,
}

fn refusal(rule: &'static str, w: &Write, fact: String, wanted: String, available: String, action: &str) -> Refusal {
    Refusal::new(rule, fact, wanted, available, action.to_string()).on(w.path.clone())
}

/// Whether `w` may be written now, against what `observed` says. The first
/// rule it breaks refuses it.
pub fn admit(w: &Write, observed: &Observed) -> Result<(), Refusal> {
    let table = ChangeTable::compiled();
    if let Some(verb) = &w.verb
        && table.is_topology(&w.path)
    {
        return Err(refusal(
            LIVE_TOPOLOGY,
            w,
            format!("the verb '{verb}' would write '{}' while the deployment serves, which says which work runs where", w.path),
            "a new revision for a change of topology".to_string(),
            format!("a live write by '{}'", w.writer),
            "Make the change a revision of the deployment; a verb may write only counts, settings bound live and routing that adds no may-edge.",
        ));
    }
    if let (Some(verb), Some((from, to))) = (&w.verb, &w.state)
        && (verb == EXPORT || verb == IMPORT)
        && from != to
    {
        return Err(refusal(
            KV_ACROSS,
            w,
            format!("'{verb}' would move kept state of fingerprint {from} into one of fingerprint {to}"),
            "the same state fingerprint at both ends".to_string(),
            format!("{from} and {to}"),
            "Let the target recompute the state (replay), or keep the request within its revision.",
        ));
    }
    if let Some(fence) = &observed.fence
        && table.fencing.rejects_lower
        && w.generation.is_none_or(|g| g < fence.generation)
    {
        return Err(refusal(
            OLDER_GENERATION,
            w,
            format!(
                "'{}' writes '{}' under generation {}, and the fence is at generation {}",
                w.writer,
                w.path,
                w.generation.map_or_else(|| "none".to_string(), |g| g.to_string()),
                fence.generation
            ),
            format!("generation {} or later", fence.generation),
            w.generation.map_or_else(|| "none".to_string(), |g| g.to_string()),
            "Read the fence again and write under its generation; a writer that lost its lease stops.",
        ));
    }
    let owner = table.writer_of(&w.path, w.how.as_deref());
    if w.writer != owner {
        return Err(refusal(
            TWO_WRITERS,
            w,
            format!("'{}' writes '{}', whose one writer while it serves is '{owner}'", w.writer, w.path),
            owner.clone(),
            w.writer.clone(),
            "Leave the field to its writer; turn the other writer off, or change the field by a revision.",
        ));
    }
    if w.leased && table.fencing.needs_time_sync.iter().any(|k| k == "lease") && observed.time_sync != Some(true) {
        return Err(refusal(
            NO_TIME_SYNC,
            w,
            format!("'{}' would hold a lease to write '{}', and the machines' clocks are not known to agree", w.writer, w.path),
            "time-sync known".to_string(),
            match observed.time_sync {
                Some(false) => "time-sync: no".to_string(),
                _ => "time-sync not said".to_string(),
            },
            "Run the operation as a revision, or make the site's time sync known (`time-sync: known` on its profile); serving continues meanwhile.",
        ));
    }
    Ok(())
}

/// The order an op's leases are taken in: by unit id, each once — one
/// global order, so two ops never wait on each other.
pub fn lease_order(units: &[String]) -> Vec<String> {
    let mut out = units.to_vec();
    out.sort();
    out.dedup();
    out
}

/// Take the leases of one op on `units` for `holder`, until `until`: every
/// one, in [`lease_order`], or none — refused when one is held by another
/// holder past `now`, or when the clocks are not known to agree.
pub fn take(units: &[String], holder: &str, until: Tick, observed: &Observed, now: Tick) -> Result<Vec<Lease>, Refusal> {
    let order = lease_order(units);
    let probe = Write {
        path: order.first().cloned().unwrap_or_default(),
        writer: holder.to_string(),
        leased: true,
        ..Write::default()
    };
    if observed.time_sync != Some(true) {
        return Err(refusal(
            NO_TIME_SYNC,
            &probe,
            format!("'{holder}' would hold leases on {} unit(s), and the machines' clocks are not known to agree", order.len()),
            "time-sync known".to_string(),
            "time-sync not known".to_string(),
            "Make the site's time sync known before any lease-based operation; serving continues meanwhile.",
        ));
    }
    let mut taken = Vec::new();
    for unit in &order {
        if let Some(other) = observed.leases.iter().find(|l| &l.unit == unit && l.holder != holder && l.until > now) {
            return Err(Refusal::new(
                LEASE_HELD,
                format!("'{holder}' needs the lease on '{unit}', which '{}' holds until {}", other.holder, other.until),
                format!("every lease of the op, taken in unit-id order ({})", order.join(", ")),
                format!("'{unit}' held by '{}'", other.holder),
                "Wait for the holder's lease to run out; the op takes none of its leases until it can take them all.",
            )
            .on(unit.clone()));
        }
        taken.push(Lease {
            unit: unit.clone(),
            holder: holder.to_string(),
            until,
        });
    }
    Ok(taken)
}

/// What the data plane holds once the control plane is gone past `now`
/// (docs/102 §8.7 rule 9): the observed slice with every drained unit whose
/// lease has run out (or that no live lease holds) resumed, as
/// `fencing.on-lease-expiry` says; units keep their revision and counts,
/// gateways their configuration generation, and splits their shares.
pub fn on_lease_expiry(observed: &Observed, now: Tick) -> ObservedSlice {
    let table = ChangeTable::compiled();
    let mut slice = observed.slice.clone();
    if table.fencing.drained_on_expiry != "resume" {
        return slice;
    }
    for u in slice.units.iter_mut().filter(|u| u.drained) {
        let held = observed.leases.iter().any(|l| l.unit == u.unit && l.until > now);
        if !held {
            u.drained = false;
        }
    }
    slice
}

/// A second writer at run time: every co-writer a target reports `enabled`
/// beside PACT's lanes (docs/102 §8.7 rule 1: the writer table lists the
/// co-writers, disabled).
pub fn second_writers(observed: &Observed) -> Vec<Refusal> {
    observed
        .slice
        .co_writers
        .iter()
        .filter(|(_, s)| *s == CoWriterState::Enabled)
        .map(|(name, _)| {
            Refusal::new(
                TWO_WRITERS,
                format!("the target's own '{name}' is enabled beside PACT's lanes on deployment '{}'", observed.deployment),
                format!("'{name}' disabled"),
                "enabled".to_string(),
                "Turn the target's own controller off as its render-target record says; PACT's lanes are the one writer of what it would write.",
            )
            .on(name.clone())
        })
        .collect()
}
