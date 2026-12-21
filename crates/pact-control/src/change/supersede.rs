//! **Supersede, priority and one rollout at a time** (docs/102 §8.4, §8.5,
//! §8.7 rules 4 and 6).
//!
//! A plan is always made from what is observed — the units, shares and fence
//! an in-flight plan left behind — never from that plan's intent. What this
//! module decides is only whether the new plan may go ahead now:
//!
//! - **priority** is `spec/serving-change.yaml` `fencing.priority` (fault >
//!   rollback > rollout > scaling > optimisation): a change of a higher
//!   priority pre-empts the one in flight, whatever its `when-superseded`
//!   says; one of a lower priority waits;
//! - **one rollout per deployment**: a change of the same priority supersedes
//!   the in-flight one per the in-flight revision's `when-superseded` —
//!   `at-next-op` (it stops at its next op boundary and the new plan takes
//!   over from what is observed) or `after-finish` (the new plan waits);
//! - an in-flight plan of the target itself is **resumed** from observed
//!   state (the control plane was lost mid-DAG).
//!
//! [`race`] orders changes given at once: a rollback racing a forward change
//! goes first, and the forward plan is superseded.

use std::collections::BTreeSet;

use super::{Plan, Priority, Status};
use crate::observed::Observed;

/// The priority order of `spec/serving-change.yaml` `fencing.priority`,
/// highest first; the kernel's order when the table says none.
pub fn priority_order() -> Vec<Priority> {
    let read: Vec<Priority> = pact_loader::serving::lock::serving_change()
        .and_then(|n| {
            let list = pact_loader::serving::at(&n, "fencing.priority")?.as_list()?.to_vec();
            Some(list.iter().filter_map(|w| w.as_str().and_then(Priority::from_word)).collect())
        })
        .unwrap_or_default();
    if read.len() == Priority::ALL.len() { read } else { Priority::ALL.to_vec() }
}

/// Where `p` stands in [`priority_order`]: 0 goes first.
pub fn rank(p: Priority) -> usize {
    priority_order().iter().position(|x| *x == p).unwrap_or(usize::MAX)
}

/// Whether a new plan may go ahead given what is in flight.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    /// Why it waits, when it does.
    pub held: Option<String>,
    /// `pre-empts:<rev>`, `supersedes:<rev>`, `resumes:<rev>`.
    pub flags: Vec<String>,
}

/// What the in-flight revision says of being superseded: its stored
/// `revision.when-superseded`, `at-next-op` when unwritten or not stored.
fn when_superseded(observed: &Observed, revision: &str) -> String {
    observed
        .running
        .iter()
        .find(|r| r.short == revision)
        .and_then(|r| r.fields().get("revision.when-superseded").and_then(|v| v.as_str().map(str::to_string)))
        .unwrap_or_else(|| "at-next-op".to_string())
}

/// Whether a plan of `target` (or a revision counted as it) at `priority`
/// may go ahead over what `observed` says is in flight.
pub fn standing(target: &str, equivalent: &BTreeSet<String>, priority: Priority, observed: &Observed) -> Standing {
    let Some(f) = &observed.in_flight else {
        return Standing::default();
    };
    if f.revision == target || equivalent.contains(&f.revision) {
        return Standing {
            held: None,
            flags: vec![format!("resumes:{}", f.revision)],
        };
    }
    let theirs = Priority::from_word(&f.priority).unwrap_or(Priority::Rollout);
    let (ours, other) = (rank(priority), rank(theirs));
    if ours < other {
        return Standing {
            held: None,
            flags: vec![format!("pre-empts:{}", f.revision)],
        };
    }
    if ours > other {
        return Standing {
            held: Some(format!(
                "a {} to {} is under way and goes first ({} outranks {})",
                theirs.word(),
                f.revision,
                theirs.word(),
                priority.word()
            )),
            flags: Vec::new(),
        };
    }
    match when_superseded(observed, &f.revision).as_str() {
        "after-finish" => Standing {
            held: Some(format!(
                "the change to {} is under way and says `when-superseded: after-finish`; this plan starts once it has finished",
                f.revision
            )),
            flags: Vec::new(),
        },
        _ => Standing {
            held: None,
            flags: vec![match &f.current {
                Some(op) => format!("supersedes:{} after its op {op}", f.revision),
                None => format!("supersedes:{}", f.revision),
            }],
        },
    }
}

/// Changes given at once, in the order they go: the highest priority first,
/// and among equals the one given last (the newest supersedes). Every plan
/// but the first is held, superseded by it.
pub fn race(plans: Vec<Plan>) -> Vec<Plan> {
    let mut indexed: Vec<(usize, Plan)> = plans.into_iter().enumerate().collect();
    indexed.sort_by(|(ia, a), (ib, b)| rank(a.priority).cmp(&rank(b.priority)).then(ib.cmp(ia)));
    let mut out: Vec<Plan> = indexed.into_iter().map(|(_, p)| p).collect();
    let Some(first) = out.first() else {
        return out;
    };
    let (winner, word) = (first.target.short.clone(), first.priority.word());
    for p in out.iter_mut().skip(1) {
        p.flags.push(format!("superseded-by:{winner}"));
        p.flags.sort();
        if p.status != Status::Refused {
            p.status = Status::Held {
                at: p.ops.first().map_or_else(|| "o1".to_string(), |o| o.id.clone()),
                why: format!(
                    "superseded by the {word} to {winner}, which goes first (fencing.priority); plan this change again from observed state once that is done"
                ),
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading the kernel's order backwards fails this.
    #[test]
    fn the_priority_order_is_the_tables() {
        assert_eq!(priority_order(), Priority::ALL.to_vec());
        assert!(rank(Priority::Rollback) < rank(Priority::Rollout));
    }
}
