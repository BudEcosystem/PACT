//! The plan is held to what the targets will really do, and to what is
//! really observed (docs/102 §8.2, §8.4, §8.7 rules 5, 8 and 12; §10):
//!
//! - **fencing**: a plan whose ops hold leases is refused where the
//!   machines' clocks are not known to agree
//!   (`serving/a-lease-without-time-sync`), and held at the first op one of
//!   whose leases another holder has;
//! - **stale**: an in-flight plan whose build is done and not seen is not
//!   planned over (`serving/a-stale-observation`), nor one that does not say
//!   which of its done ops built;
//! - **nothing running, too few devices**: refused, never ready below the
//!   target's floors;
//! - **devices per unit by revision**: an old unit is costed by its own
//!   revision's shape, not the target's;
//! - **the ramp**: an interleaved plan shifts along `revision.ramp`, never
//!   past the canary step before a gate that is not dark;
//! - **counts**: each build says how many instances of each pool exist once
//!   it is applied (the reduced dark unit is one of each), and each verify
//!   waits for that many;
//! - **what the render restarts**: a build whose objects restart units of
//!   another revision (the render's `disturbs`) says so.
//!
//! Mutation, measured: `leases` not called in `plan_with` fails
//! `a_lease_based_plan_needs_time_sync` and
//! `a_lease_held_by_another_holds_the_plan`; `in_flight_stale` returning
//! nothing fails `a_build_done_and_not_seen_plans_nothing`; dropping the
//! `fits` refusal of `interleaved` and `floors_met` fails
//! `nothing_running_and_too_few_devices_is_refused`; `Context::shape`
//! reading only the unit id (the target's shape) fails
//! `an_old_unit_is_costed_by_its_own_revision`; shifting the capacity share
//! before a gate that is not dark fails
//! `no_shift_passes_the_canary_before_its_gate`; leaving `replicas` unset
//! fails `the_reduced_dark_unit_is_applied_as_one_of_each`; leaving
//! `fold_disturbs` out of `step` fails
//! `a_build_that_restarts_another_revisions_units_says_so`.

mod plan_live;
mod support;

use pact_control::change::fence::{LEASE_HELD, NO_TIME_SYNC};
use pact_control::change::plan::NO_PLAN;
use pact_control::change::{OpKind, Status};
use pact_control::gate::{GateDecision, GateNeed, VerdictState};
use pact_control::observed::{InFlight, Lease, STALE};
use plan_live::*;
use support::running;

#[test]
fn a_lease_based_plan_needs_time_sync() {
    let (_root, r12, mut r13) = r12_r13();
    for sync in [None, Some(false)] {
        let mut o = spare(&r12);
        o.time_sync = sync;
        let p = plan_of(&mut r13, &o).plan;
        assert_eq!(p.status, Status::Refused, "{sync:?}: {:#}", p.to_json());
        assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [NO_TIME_SYNC], "{sync:?}");
    }
}

#[test]
fn a_lease_held_by_another_holds_the_plan() {
    let (_root, r12, mut r13) = r12_r13();
    let mut o = spare(&r12);
    let writers = r13.rd.pool("writers").unwrap().unit.id.clone();
    o.leases = vec![Lease {
        unit: writers,
        holder: "another-deployment-planner".to_string(),
        until: 1_000_000_000,
    }];
    let p = plan_of(&mut r13, &o).plan;
    match &p.status {
        Status::Held { at, why } => {
            assert_eq!(at, &p.ops[0].id, "the reserve of the writers waits");
            assert!(why.contains("another-deployment-planner"), "{why}");
            assert!(why.contains(LEASE_HELD) || why.contains("holds until"), "{why}");
        }
        other => panic!("{other:?}: {:#}", p.to_json()),
    }
    // A lease that has run out holds nothing.
    o.leases[0].until = 0;
    assert_eq!(plan_of(&mut r13, &o).plan.status, Status::Ready);
}

#[test]
fn a_build_done_and_not_seen_plans_nothing() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let first = plan_of(&mut r13, &observed);
    let build = first.plan.ops.iter().find(|o| o.op == OpKind::BuildPool).unwrap().id.clone();
    // The build is done, and what is observed is still what was there before.
    let mut at = observed.clone();
    at.in_flight = Some(InFlight {
        revision: r13.short(),
        done: first.plan.ops[..4].iter().map(|o| o.id.clone()).collect(),
        builds: Some(vec![build.clone()]),
        priority: "rollout".to_string(),
        ..InFlight::default()
    });
    let p = plan_of(&mut r13, &at).plan;
    assert_eq!(p.status, Status::Refused, "{:#}", p.to_json());
    assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [STALE]);
    assert!(p.refusals[0].fact.contains(&build), "{}", p.refusals[0].fact);
    // Not saying which ops built is no better.
    if let Some(f) = at.in_flight.as_mut() {
        f.builds = None;
    }
    let p = plan_of(&mut r13, &at).plan;
    assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [STALE], "{:#}", p.to_json());
}

#[test]
fn nothing_running_and_too_few_devices_is_refused() {
    let (_root, r12, mut r13) = r12_r13();
    let mut o = r12_running(&r12, 4);
    o.slice.units.clear();
    o.running.clear();
    let p = plan_of(&mut r13, &o).plan;
    assert_eq!(p.status, Status::Refused, "six devices are needed, four are free: {:#}", p.to_json());
    assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [NO_PLAN]);
    o.capacity.get_mut("gpu-80g").unwrap().free = 6;
    assert_eq!(plan_of(&mut r13, &o).plan.status, Status::Ready);
}

#[test]
fn an_old_unit_is_costed_by_its_own_revision() {
    let (root, _r12, r13) = r12_r13();
    // r13 runs (one reader and two writers, two devices each) on six devices,
    // none free; r16 gives each writer four devices and keeps one: six in
    // all, but only once both two-device writers are gone, and r13 needs a
    // writer while it serves.
    let writers = "  writers:\n    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n";
    assert!(r13_text().contains(writers));
    let r16_text = r13_text().replacen(
        writers,
        "  writers:\n    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {devices-per-pod: 4, parallel: {tp: 4}}\n",
        1,
    )
    .replacen("    writers: {at-least: 2, at-most: 6}", "    writers: {at-least: 1, at-most: 6}", 1);
    assert!(r16_text.contains("writers: {at-least: 1"));
    let mut r16 = compile_as(&root, &r16_text);
    let o = running(&r13.rd, &r13.lock, &[("gpu-80g", 0, 6)]);
    let p = plan_of(&mut r16, &o).plan;
    assert_eq!(p.status, Status::Refused, "a drained two-device writer frees two devices, not four: {:#}", p.to_json());
    assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [NO_PLAN]);
}

fn gate(dark: bool) -> GateDecision {
    GateDecision {
        need: GateNeed::Full,
        dark,
        verdict: VerdictState::Missing,
        ..GateDecision::default()
    }
}

#[test]
fn no_shift_passes_the_canary_before_its_gate() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_with_gate(&mut r13, &full(&r12), Some(gate(false))).plan;
    let at = p.ops.iter().position(|o| o.op == OpKind::Gate).unwrap_or_else(|| panic!("{:#}", p.to_json()));
    assert!(matches!(&p.status, Status::Held { at: held, .. } if *held == p.ops[at].id), "{:?}", p.status);
    let before: Vec<f64> = p.ops[..at].iter().filter(|o| o.op == OpKind::ShiftSplit).flat_map(|o| o.steps.clone()).collect();
    assert_eq!(before, vec![0.01], "only the canary step runs before the gate: {:#}", p.to_json());
    let all: Vec<f64> = p.ops.iter().filter(|o| o.op == OpKind::ShiftSplit).flat_map(|o| o.steps.clone()).collect();
    assert_eq!(all, vec![0.01, 0.1, 0.5, 1.0], "the ramp as written: {:#}", p.to_json());
}

#[test]
fn the_reduced_dark_unit_is_applied_as_one_of_each() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_with_gate(&mut r13, &full(&r12), Some(gate(true))).plan;
    assert!(p.flags.iter().any(|f| f == "reduced-dark-unit"), "{:#}", p.to_json());
    let gate_at = p.ops.iter().position(|o| o.op == OpKind::Gate).unwrap();
    let dark = p.ops[..gate_at].iter().find(|o| o.op == OpKind::Rebuild).unwrap_or_else(|| panic!("{:#}", p.to_json()));
    let one_each = [("readers".to_string(), 1), ("writers".to_string(), 1)].into_iter().collect();
    assert_eq!(dark.replicas, one_each, "{:#}", p.to_json());
    let verify = &p.ops[gate_at - 1];
    assert_eq!(verify.op, OpKind::Verify);
    assert_eq!(verify.replicas, dark.replicas, "the verify waits for what the build made");
    // Every later build says how many it leaves, up to the floors.
    let last = p.ops.iter().rev().find(|o| o.op == OpKind::Rebuild && !o.units.is_empty()).unwrap();
    assert_eq!(last.replicas.get("writers"), Some(&2), "{:#}", p.to_json());
}

#[test]
fn a_build_that_restarts_another_revisions_units_says_so() {
    let (root, _r12, r13) = r12_r13();
    let mut r14 = compile_as(&root, &r14_text());
    let o = running(&r13.rd, &r13.lock, &[("gpu-80g", 8, 16)]);
    let p = plan_of(&mut r14, &o).plan;
    assert_eq!(p.status, Status::Ready, "{:#}", p.to_json());
    let build = p.ops.iter().find(|o| o.op == OpKind::BuildPool).unwrap();
    let writers = r13.rd.pool("writers").unwrap().unit.id.clone();
    let readers = r13.rd.pool("readers").unwrap().unit.id.clone();
    let restarted: Vec<&String> = build.disturbs.iter().filter(|d| d.starts_with(&format!("{writers}@{}", r13.short()))).collect();
    assert_eq!(restarted.len(), 2, "r14's writers object is r13's: both r13 writers restart: {:#}", p.to_json());
    assert!(!build.disturbs.iter().any(|d| d.starts_with(&readers)), "the readers are kept across");
}
