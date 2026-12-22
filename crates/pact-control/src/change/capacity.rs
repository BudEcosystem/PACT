//! **`capacity-at-least` from observed load** (docs/102 §8.3: "capacity at
//! least the promises at `planned-for`").
//!
//! The invariant counts the units serving traffic, at every step of a plan.
//! How many it must be:
//!
//! - **per pool** of a revision, the larger of its floor
//!   (`replicas.pools.<p>.at-least`, 1 unwritten) and
//!   ⌈observed sessions ÷ the sessions one member keeps on the pool's device
//!   class⌉: every pool of a revision serves every session it is sent, so
//!   each must hold them all;
//!   capped, for the target, at the pool's `at-most`;
//! - **per revision**, the sum over its pools;
//! - **the invariant**, the smaller of the previous revision's sum (the one
//!   most traffic is sent to) and the target's — the two revisions share the
//!   traffic while the change runs, and the smaller is what the load needs of
//!   whichever serves it.
//!
//! The target is built to its per-pool count, not to its floor alone
//! ([`AtLeast::target`], written over the target's floors in the planner's
//! context): a plan that ended with fewer units than the observed sessions
//! need would break the invariant it keeps.
//!
//! The observed sessions are the `sessions` metric of the observed state
//! ([`crate::observed::sessions`]); the sessions one member keeps are the
//! deployment's measurement's `per-class` (`measurements/<d>.yaml`, read by
//! [`per_class`]). When either is unknown — no `sessions` sample, a sample
//! whose value is not known, no measurement, or no `per-class` figure for a
//! pool's device class — the floors alone size it (each pool its floor) and
//! the plan is flagged `capacity-from-floors`: the count says nothing of the
//! load.

use std::collections::BTreeMap;

use pact_loader::serving::{Catalogue, text_of};

use super::simulate::{Context, State};
use crate::observed::{self, Observed};

/// The flag of a plan whose `capacity-at-least` is the floors alone: the
/// observed sessions, or the sessions a member keeps, are not known.
pub const FROM_FLOORS: &str = "capacity-from-floors";

/// What `capacity-at-least` is, and what it was read from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AtLeast {
    /// `None` when nothing ran before (no previous revision is sent traffic).
    pub n: Option<u64>,
    /// The floors alone sized it: the load is not known.
    pub from_floors: bool,
    /// The target's pools → the units each needs: the larger of its floor
    /// and what the load needs, within its `at-most`. Empty when the load is
    /// not known (the floors stand).
    pub target: BTreeMap<String, i64>,
}

/// `capacity-at-least` of a change from `start`, the observed `sessions`
/// and the sessions one member keeps per device class.
/// `at_most` is the target's pool → its `replicas.pools.<p>.at-most`, where
/// written.
pub fn at_least(ctx: &Context, start: &State, observed: &Observed, per_class: Option<&BTreeMap<String, f64>>, at_most: &BTreeMap<String, i64>) -> AtLeast {
    let Some(old) = start
        .shares
        .iter()
        .filter(|(label, v)| !ctx.is_target(label) && **v > 0.0)
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.0.cmp(a.0)))
        .map(|(label, _)| label.clone())
    else {
        return AtLeast::default();
    };
    let sessions = observed::sessions(observed);
    let mut from_floors = false;
    let mut need = |label: &str, cap: &BTreeMap<String, i64>| -> BTreeMap<String, i64> {
        let Some(rev) = ctx.revisions.get(label) else {
            return BTreeMap::new();
        };
        rev.floors
            .iter()
            .map(|(pool, floor)| {
                let floor = (*floor).max(0);
                let per = class_of(ctx, label, pool).and_then(|c| per_class.and_then(|m| m.get(&c)).copied()).filter(|x| *x > 0.0);
                let n = match (sessions, per) {
                    (Some(s), Some(per)) => {
                        let load = (s.max(0.0) / per).ceil() as i64;
                        let load = cap.get(pool).map_or(load, |hi| load.min(*hi));
                        floor.max(load)
                    }
                    _ => {
                        from_floors = true;
                        floor
                    }
                };
                (pool.clone(), n)
            })
            .collect()
    };
    let previous = need(&old, &BTreeMap::new());
    let target = need(&ctx.target.clone(), at_most);
    let sum = |m: &BTreeMap<String, i64>| m.values().map(|v| (*v).max(0) as u64).sum::<u64>();
    AtLeast {
        n: Some(sum(&previous).min(sum(&target))),
        from_floors,
        target: if from_floors { BTreeMap::new() } else { target },
    }
}

/// The device class of `pool` at revision `label`: the class of the unit
/// of that pool, as that revision shapes it.
fn class_of(ctx: &Context, label: &str, pool: &str) -> Option<String> {
    ctx.by_revision
        .iter()
        .filter(|((_, rev), shape)| rev == label && shape.pool == pool)
        .map(|(_, shape)| shape.class.clone())
        .next()
        .or_else(|| ctx.shapes.values().find(|s| s.pool == pool).map(|s| s.class.clone()))
}

/// The sessions one member of `deployment` keeps at once, per device class:
/// its measurement's `per-class` (`measurements/<deployment>.yaml`), each
/// figure a positive number. `None` when it has no measurement or the
/// measurement says nothing per class.
pub fn per_class(cat: &Catalogue, deployment: &str) -> Option<BTreeMap<String, f64>> {
    let node = cat.measurement(deployment)?.get("per-class")?;
    let out: BTreeMap<String, f64> = node
        .as_map()?
        .iter()
        .filter_map(|(class, e)| Some((class.clone(), text_of(&e.node)?.trim().parse::<f64>().ok().filter(|x| *x > 0.0)?)))
        .collect();
    (!out.is_empty()).then_some(out)
}
