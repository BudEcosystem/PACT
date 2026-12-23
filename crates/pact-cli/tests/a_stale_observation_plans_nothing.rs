//! **A stale observation plans nothing** (docs/102 §8.7 rules 3 and 8: plans
//! come from observation, under the fence's generation).
//!
//! The diff refuses — `serving/a-stale-observation`, and nothing else is
//! said, so nothing is planned — when the reads were taken under a fence
//! generation older than the fence's, or when a unit runs a revision whose
//! stored compile output is missing. The planner also asks
//! `observed::stale` with the ops it knows build units: a plan in flight
//! whose build is done while no unit runs its revision has not been seen yet.
//!
//! The hole: a plan made from reads a newer writer has overtaken repeats or
//! undoes that writer's ops.
//!
//! Mutations, measured (in `crates/pact-control/src/observed.rs` `stale`):
//! dropping the generation check fails `reads_under_an_older_generation_plan_nothing`;
//! dropping the stored-output check fails
//! `a_unit_whose_revision_is_not_stored_plans_nothing`; dropping the
//! in-flight check fails `a_done_build_not_yet_seen_is_stale`; and in
//! `diff.rs`, not returning early on a stale observation fails the first two
//! (units and changes are listed).

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::diff::diff;
use pact_control::observed::{Fence, InFlight, STALE, stale};
use support::*;

fn base() -> (pact_loader::serving::resolved::ResolvedDeployment, pact_loader::serving::lock::Lock) {
    let c = checked(&overlay("serving-observed", &[("deployments/observed/deployment.yaml", "writers: {at-least: 2,", "writers: {at-least: 3,")]));
    compile(&c, "observed")
}

fn fresh_state() -> (pact_loader::serving::resolved::ResolvedDeployment, pact_loader::serving::lock::Lock, pact_control::observed::Observed) {
    let (rd, lock) = base();
    let mut o = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    o.fence = Some(Fence {
        generation: 4,
        holder: "reconciler-a".into(),
        lease_until: 100,
    });
    o.generation_seen = Some(4);
    for u in &mut o.slice.units {
        u.ready = Some(1);
    }
    (rd, lock, o)
}

#[test]
fn a_fresh_observation_is_planned_from() {
    let (rd, lock, o) = fresh_state();
    assert!(stale(&o, &[]).is_empty());
    let d = diff(&rd, &lock, &o);
    assert!(d.refusals.is_empty(), "{:#?}", d.refusals);
    assert!(!d.units.is_empty(), "the short readers and writers are built");
}

#[test]
fn reads_under_an_older_generation_plan_nothing() {
    let (rd, lock, mut o) = fresh_state();
    o.generation_seen = Some(3);
    let d = diff(&rd, &lock, &o);
    assert_eq!(d.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [STALE]);
    assert!(d.changes.is_empty() && d.units.is_empty() && d.migrations.is_empty() && d.drift.is_empty(), "{:#?}", d);
}

#[test]
fn a_unit_whose_revision_is_not_stored_plans_nothing() {
    let (rd, lock, mut o) = fresh_state();
    o.slice.units[0].revision = Some("0123456789ab".into());
    let d = diff(&rd, &lock, &o);
    assert_eq!(d.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [STALE]);
    assert!(d.refusals[0].fact.contains("0123456789ab"), "{}", d.refusals[0].fact);
    assert!(d.units.is_empty() && d.changes.is_empty());
}

#[test]
fn a_done_build_not_yet_seen_is_stale() {
    let (_, lock, mut o) = fresh_state();
    o.in_flight = Some(InFlight {
        revision: "fedcba987654".into(),
        plan_digest: "sha256:p".into(),
        done: vec!["o1".into(), "o2".into()],
        current: Some("o3".into()),
        step: None,
        started_at: 0,
        priority: "rollout".into(),
        builds: None,
    });
    assert!(stale(&o, &["o3".to_string()]).is_empty(), "its build is not done yet");
    let said = stale(&o, &["o2".to_string()]);
    assert_eq!(said.iter().map(|r| r.rule).collect::<Vec<_>>(), [STALE]);
    if let Some(f) = &mut o.in_flight {
        f.revision = lock.short();
    }
    assert!(stale(&o, &["o2".to_string()]).is_empty(), "its units are seen");
}
