//! **Holds** (docs/102 §8.3, §8.5; plan §4.7): whether an op of a plan may
//! advance, given what is observed and how long it has run.
//!
//! - A **shift** advances past a step only when every `holds-if` condition
//!   holds (a conjunction), its sample floor (`at-least-samples`) and its
//!   time floor (each condition's `over`) are both met. A value that is not
//!   known never passes: `when-unknown: hold` holds, `restore-previous`
//!   stalls (and the plan's `on-stall` restores).
//! - A **verify** advances only when every pool it built has as many ready
//!   instances at the plan's generation as the op says it has once built (a
//!   render half-applied across targets holds), the routed request and the
//!   hand-off it checks were seen on the revision it verifies, and every
//!   gateway replica acknowledges the plan's generation (replicas that
//!   disagree hold the shift).
//! - A **drain** advances once every instance it names is drained (per unit
//!   and revision, as many drained replicas as it names), or `drain-within`
//!   has passed.
//! - A shift's conditions read only samples measured on the revision it
//!   sends traffic to, over exactly the window each names.
//! - A **gate** advances only on a passed verdict.
//! - A **retire** waits for sessions pinned to the revision it retires, up to
//!   `sessions.up-to` and never past `finish-within`; then the policy applies
//!   (the op's `in-flight`) and it advances.
//!   A retire that says `keep-previous(<length>)` first keeps the previous
//!   revision that long after the last shift (`keeps-previous-for`, or the
//!   gate's detection horizon: [`super::keep`]); that wait is by design, so
//!   it holds and never stalls.
//! - Any op still held past the plan's `finish-within` **stalls**.
//! - **A restart budget spent during a rollout is a hold hit.** A verify, a
//!   gate or a shift — the ops that judge the revision they act at — stalls
//!   when a unit of that revision has been restarted more times than its
//!   pool's `restarts.at-most` (read off the revision's stored compile
//!   output, `pools.<p>.restarts.at-most`), naming the unit; the plan's
//!   `on-stall` then applies. The observer reports `restarts` counted over
//!   the budget's `within`. A unit whose restarts are not known, in a pool
//!   with a budget, holds the op: never a stall on what is not known, never
//!   a pass either. A pool with no budget written is not held to one.
//!
//! Elapsed time is an input: `elapsed` is how long the op (or the current
//! step) has run; the plan's own time is the observed state's `taken-at` less
//! its in-flight `started-at`. No clock is read.

use std::time::Duration;

use super::members;
use super::{Advance, Comparator, HoldCondition, OpKind, PlanOp, WhenUnknown};
use crate::observed::{MetricSample, Observed};

/// The length of time a check `<word>(<length>)` names, for `word`.
fn length_in(op: &PlanOp, word: &str) -> Option<(String, Duration)> {
    op.checks.iter().find_map(|c| {
        let inner = c.strip_prefix(word)?.strip_prefix('(')?.strip_suffix(')')?;
        crate::duration(inner).map(|d| (inner.to_string(), d))
    })
}

fn seconds(d: Duration) -> String {
    let s = d.as_secs();
    if s.is_multiple_of(3600) && s > 0 {
        format!("{}h", s / 3600)
    } else if s.is_multiple_of(60) && s > 0 {
        format!("{}m", s / 60)
    } else {
        format!("{s}s")
    }
}

/// The sample a condition reads: measured on `revision` (the one the shift
/// sends traffic to), of the same name and statistic, the quantile it names
/// and exactly the window it names (any, the first, when it names none).
/// A sample of another window, of the whole deployment or of another
/// revision is not this condition's value: unknown.
fn sample<'a>(c: &HoldCondition, observed: &'a Observed, revision: &str) -> Option<&'a MetricSample> {
    let mut found: Vec<&MetricSample> = observed
        .metrics
        .iter()
        .filter(|m| m.name == c.name && m.statistic == c.statistic && (c.at.is_none() || m.at == c.at))
        .filter(|m| m.revision.as_deref() == Some(revision))
        .filter(|m| c.over.is_none() || m.over == c.over)
        .collect();
    found.sort_by_key(|m| m.over.clone());
    found.first().copied()
}

fn compare_words(c: &Comparator) -> String {
    match c {
        Comparator::LessThan(x) => format!("less than {x}"),
        Comparator::MoreThan(x) => format!("more than {x}"),
        Comparator::Kept => "kept".to_string(),
    }
}

/// A unit of `op`'s revision past its pool's restart budget (a stall), or
/// one whose restarts are not known (a hold); `None` when every unit of a
/// pool with a budget is within it.
fn restart_budget(op: &PlanOp, observed: &Observed) -> Option<Advance> {
    if !matches!(op.op, OpKind::Verify | OpKind::Gate | OpKind::ShiftSplit) {
        return None;
    }
    let fields = observed.running.iter().find(|r| r.short == op.revision)?.fields();
    let budget = |pool: &str| -> Option<(i64, Option<String>)> {
        let n = fields.get(&format!("pools.{pool}.restarts.at-most"))?;
        let n = n.as_i64().or_else(|| n.as_str().and_then(|t| t.trim().parse().ok()))?;
        let within = fields.get(&format!("pools.{pool}.restarts.within")).and_then(|w| w.as_str().map(str::to_string));
        Some((n, within))
    };
    let mut units: Vec<&pact_loader::serving::resolved::ObservedUnit> =
        observed.slice.units.iter().filter(|u| u.revision.as_deref() == Some(op.revision.as_str())).collect();
    units.sort_by(|a, b| (&a.unit, &a.role).cmp(&(&b.unit, &b.role)));
    let mut unknown = Vec::new();
    for u in units {
        let Some(pool) = u.pool.as_deref() else {
            continue;
        };
        let Some((at_most, within)) = budget(pool) else {
            continue;
        };
        match u.restarts {
            Some(r) if r > at_most => {
                return Some(Advance::Stall {
                    why: format!(
                        "unit {} of pool {pool} at {} has restarted {r} time(s), past its budget of {at_most}{}: the plan's on-stall applies",
                        u.unit,
                        op.revision,
                        within.map_or_else(String::new, |w| format!(" within {w}"))
                    ),
                });
            }
            Some(_) => {}
            None => unknown.push(format!("unit {} of pool {pool}", u.unit)),
        }
    }
    (!unknown.is_empty()).then(|| Advance::Hold {
        why: format!("the restarts of {} are unknown (an unknown value never passes)", unknown.join(", ")),
    })
}

/// Whether `op` may advance.
pub fn holds(op: &PlanOp, observed: &Observed, elapsed: Duration) -> Advance {
    if let Some(Advance::Stall { why }) = restart_budget(op, observed) {
        return Advance::Stall { why };
    }
    let plan_elapsed = observed
        .in_flight
        .as_ref()
        .map_or(elapsed, |f| Duration::from_secs(observed.taken_at.saturating_sub(f.started_at)).max(elapsed));
    let finish = length_in(op, "finish-within");
    let past = |why: String| match &finish {
        Some((written, d)) if plan_elapsed > *d => Advance::Stall {
            why: format!("{why}; past finish-within {written} ({} elapsed)", seconds(plan_elapsed)),
        },
        _ => Advance::Hold { why },
    };
    let why: Vec<String> = match op.op {
        OpKind::Reserve => match observed.fence.as_ref().map(|f| f.generation).max(observed.generation_seen) {
            Some(g) if op.fence.is_none_or(|want| g >= want) => Vec::new(),
            seen => vec![format!(
                "the fence is at generation {}, not yet {}",
                seen.map_or_else(|| "unknown".to_string(), |g| g.to_string()),
                op.fence.unwrap_or(0)
            )],
        },
        OpKind::Verify => verify(op, observed),
        OpKind::Gate => {
            if op.checks.iter().any(|c| c == "verdict(passed)") {
                Vec::new()
            } else {
                let state = op.checks.iter().find_map(|c| c.strip_prefix("verdict(")?.strip_suffix(')')).unwrap_or("unknown");
                vec![format!("the gate's verdict is {state}")]
            }
        }
        OpKind::ShiftSplit => {
            let (unknown, rest) = conditions(op, observed, elapsed);
            if !unknown.is_empty() && op.when_unknown == Some(WhenUnknown::RestorePrevious) {
                return Advance::Stall {
                    why: format!("{} unknown, and `when-unknown: restore-previous` puts the previous revision back", unknown.join(", ")),
                };
            }
            let mut why: Vec<String> = unknown.iter().map(|n| format!("{n} unknown (an unknown value never passes)")).collect();
            why.extend(rest);
            why
        }
        OpKind::Drain => {
            // Every instance it names drained: per unit and revision, the
            // drained replicas observed are at least the instances named.
            let mut named: std::collections::BTreeMap<(String, String), i64> = std::collections::BTreeMap::new();
            for (unit, rev, _) in op.units.iter().filter_map(|id| super::simulate::parse_instance(id)) {
                *named.entry((unit, rev)).or_insert(0) += 1;
            }
            let drained = !named.is_empty()
                && named.iter().all(|((unit, rev), n)| {
                    let rows = observed.slice.units.iter().filter(|u| &u.unit == unit && u.revision.as_deref() == Some(rev.as_str()));
                    members::count(rows, |u| u.drained, members::replicas) >= *n
                });
            let within = op.drain_within.as_deref().and_then(crate::duration);
            if drained || within.is_some_and(|d| elapsed >= d) {
                Vec::new()
            } else {
                vec![format!("{} unit(s) not yet drained", op.units.len())]
            }
        }
        OpKind::Retire if !op.checks.iter().any(|c| c == "sessions-ended") => Vec::new(),
        OpKind::Retire => {
            if let Some((written, keep)) = length_in(op, super::keep::KEEP_PREVIOUS)
                && elapsed < keep
            {
                return Advance::Hold {
                    why: format!(
                        "{} is kept {written} after the last shift (keeps-previous-for), so going back is quick; {} so far",
                        op.revision,
                        seconds(elapsed)
                    ),
                };
            }
            let pinned: u64 = observed.sessions.iter().filter(|s| s.revision == op.revision).map(|s| s.pinned).sum();
            let up_to = op.drain_within.as_deref().and_then(crate::duration);
            let limit = match (up_to, finish.as_ref().map(|(_, d)| *d)) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let waited = limit.is_some_and(|l| elapsed >= l) || finish.as_ref().is_some_and(|(_, d)| plan_elapsed >= *d);
            if pinned == 0 || waited {
                return Advance::Advance;
            }
            return Advance::Hold {
                why: format!(
                    "{pinned} session(s) pinned to {}; waiting up to {}, then `{}`",
                    op.revision,
                    limit.map_or_else(|| "their end".to_string(), seconds),
                    op.in_flight.as_deref().unwrap_or("drain")
                ),
            };
        }
        OpKind::BuildPool | OpKind::Rebuild | OpKind::Verb | OpKind::Rotate | OpKind::Release => Vec::new(),
    };
    let mut why = why;
    if let Some(Advance::Hold { why: budget }) = restart_budget(op, observed) {
        why.push(budget);
    }
    if why.is_empty() { Advance::Advance } else { past(why.join("; ")) }
}

/// What a shift's conditions say: the names not known, and every other
/// reason it may not advance (sample floor, time floor, a condition broken).
fn conditions(op: &PlanOp, observed: &Observed, elapsed: Duration) -> (Vec<String>, Vec<String>) {
    let mut unknown = Vec::new();
    let mut why = Vec::new();
    let mut conds: Vec<&HoldCondition> = op.holds_if.iter().collect();
    conds.sort_by(|a, b| a.name.cmp(&b.name));
    for c in conds {
        let Some(m) = sample(c, observed, &op.revision) else {
            unknown.push(c.name.clone());
            continue;
        };
        let Some(v) = m.value else {
            unknown.push(c.name.clone());
            continue;
        };
        if let Some(floor) = op.at_least_samples
            && m.samples < floor
        {
            why.push(format!("{} has {} sample(s) of the {floor} a step needs", c.name, m.samples));
        }
        if let Some(over) = c.over.as_deref().and_then(crate::duration)
            && elapsed < over
        {
            why.push(format!("{} is read over {}, and the step has run {}", c.name, seconds(over), seconds(elapsed)));
        }
        let ok = match c.comparator {
            Comparator::LessThan(x) => v < x,
            Comparator::MoreThan(x) => v > x,
            // The observer reports a promise kept as 1, broken as 0.
            Comparator::Kept => v >= 1.0,
        };
        if !ok {
            why.push(format!("{} {} {v} is not {}", c.name, c.statistic, compare_words(&c.comparator)));
        }
    }
    (unknown, why)
}

/// Why a verify may not advance: a pool with fewer ready instances at the
/// plan's generation than the op says it has once built (one, when it says
/// none), a check not seen on the revision it verifies, gateway replicas
/// that disagree.
fn verify(op: &PlanOp, observed: &Observed) -> Vec<String> {
    let mut why = Vec::new();
    let want = op.fence;
    for pool in &op.pools {
        let mut units: std::collections::BTreeMap<&str, Vec<&pact_loader::serving::resolved::ObservedUnit>> = std::collections::BTreeMap::new();
        for u in observed.slice.units.iter().filter(|u| {
            u.pool.as_deref() == Some(pool.as_str()) && u.revision.as_deref() == Some(op.revision.as_str()) && !u.drained
        }) {
            units.entry(u.unit.as_str()).or_default().push(u);
        }
        let ready: i64 = units
            .into_values()
            .map(|rows| members::count(rows, |u| want.is_none_or(|g| u.generation.is_some_and(|ug| ug >= g)), |u| u.ready.unwrap_or(0)))
            .sum();
        let needed = op.replicas.get(pool).copied().unwrap_or(1).max(1) as i64;
        if ready < needed {
            why.push(format!(
                "half-applied: pool {pool} has {ready} ready of the {needed} it needs at {}{}",
                op.revision,
                want.map_or_else(String::new, |g| format!(" generation {g}"))
            ));
        }
    }
    for check in &op.checks {
        match check.as_str() {
            "routed-request" | "hand-off-kv" => {
                // Seen on the revision it verifies: a request answered by
                // another revision says nothing of this one.
                let seen = observed.metrics.iter().find(|m| m.name == *check && m.revision.as_deref() == Some(op.revision.as_str()));
                match seen.and_then(|m| m.value) {
                    Some(v) if v > 0.0 => {}
                    Some(_) => why.push(format!("no {check} has succeeded on {}", op.revision)),
                    None => why.push(format!("{check} unknown (an unknown value never passes)")),
                }
            }
            "gateway-acks" => {
                let replicas = &observed.slice.gateway_replicas;
                if replicas.is_empty() {
                    why.push("no gateway replica has acknowledged a configuration generation".to_string());
                }
                let behind: Vec<String> = replicas
                    .iter()
                    .filter(|(_, g)| want.is_some_and(|w| g.is_none_or(|g| g < w)))
                    .map(|(r, g)| format!("{r} at {}", g.map_or_else(|| "unknown".to_string(), |g| g.to_string())))
                    .collect();
                if !behind.is_empty() {
                    why.push(format!(
                        "gateway replicas disagree: {} of generation {}",
                        behind.join(", "),
                        want.map_or_else(|| "?".to_string(), |g| g.to_string())
                    ));
                }
            }
            _ => {}
        }
    }
    why
}
