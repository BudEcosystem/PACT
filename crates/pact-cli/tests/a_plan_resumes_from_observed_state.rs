//! A plan resumes from observed state (docs/102 §8.7 rule 8, "status and
//! plans come from observation"; §10 "control plane lost mid-DAG … C5
//! resumes from observed state").
//!
//! r12 → r13's surge is stopped at every op boundary (the control plane is
//! lost), and r13 is planned again from what is observed there, its own
//! plan in flight. The new plan resumes it: it says so, it never builds what
//! is already built (the units at r13 count), its ramp starts at the share
//! already sent, its fence is above the generation observed, and run op by
//! op from there it keeps every invariant and converges on r13.
//!
//! The interleaved plan of the full site (no device free), with no gate and
//! with a dark gate (its reduced dark unit made from drained r12 units), is
//! resumed at every boundary too: units it drained are taken over by the
//! next rebuild (they hold the devices it needs), never left drained.
//!
//! Mutation, measured: counting only the units the in-flight plan has not
//! yet built from its intent (building every r13 floor unit again, ignoring
//! observed r13 units in `deficits` of `change/plan.rs`) fails
//! `every_boundary_resumes_without_building_twice`; leaving drained units
//! out of what a rebuild takes over (`reclaimable` empty in `change/plan.rs`)
//! fails `every_boundary_of_the_interleaved_plan_resumes` at the boundary
//! after its drain, refused with `capacity-at-least(3)`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::{OpKind, Status};
use pact_control::gate::{GateDecision, GateNeed, VerdictState};
use plan_live::*;

#[test]
fn every_boundary_resumes_without_building_twice() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let first = plan_of(&mut r13, &observed);
    let built = first.plan.ops.iter().position(|o| o.op == OpKind::BuildPool).unwrap();
    for done in 0..=first.plan.ops.len() {
        let at = boundary(&first, &observed, done, None);
        let again = plan_of(&mut r13, &at);
        let label = format!("boundary {done}");
        assert_eq!(again.plan.status, Status::Ready, "{label}: {:#}", again.plan.to_json());
        assert!(again.plan.flags.iter().any(|f| *f == format!("resumes:{}", r13.short())), "{label}: {:?}", again.plan.flags);
        let building: usize = again.plan.ops.iter().filter(|o| matches!(o.op, OpKind::BuildPool | OpKind::Rebuild)).map(|o| o.units.len()).sum();
        if done > built {
            assert_eq!(building, 0, "{label}: r13's units are already built\n{:#}", again.plan.to_json());
        }
        let generation = at.generation_seen.unwrap_or(0);
        assert!(again.plan.ops.iter().all(|o| o.fence.is_none_or(|f| f > generation)), "{label}: fenced above {generation}");
        if let Some(first_shift) = again.plan.ops.iter().find(|o| o.op == OpKind::ShiftSplit) {
            let sent = at.slice.split_shares.iter().find(|(r, _)| *r == r13.short()).map_or(0.0, |(_, s)| *s);
            assert!(first_shift.steps[0] > sent, "{label}: the ramp starts above {sent}: {:?}", first_shift.steps);
        }
        let end = run_all(&again, &at).unwrap_or_else(|e| panic!("{label}: {e}"));
        converged_on(&end, &r13.short()).unwrap_or_else(|e| panic!("{label}: {e}"));
    }
}

fn dark_passed() -> GateDecision {
    GateDecision {
        need: GateNeed::Full,
        dark: true,
        verdict: VerdictState::Passed,
        ..GateDecision::default()
    }
}

#[test]
fn every_boundary_of_the_interleaved_plan_resumes() {
    for gate in [None, Some(dark_passed())] {
        let (_root, r12, mut r13) = r12_r13();
        let observed = full(&r12);
        let first = plan_with_gate(&mut r13, &observed, gate.clone());
        let label0 = if gate.is_some() { "dark gate" } else { "no gate" };
        assert_eq!(first.plan.status, Status::Ready, "{label0}: {:#}", first.plan.to_json());
        assert!(first.plan.ops.iter().any(|o| o.op == OpKind::Drain), "{label0}: interleaved");
        for done in 0..=first.plan.ops.len() {
            let at = boundary(&first, &observed, done, None);
            let again = plan_with_gate(&mut r13, &at, gate.clone());
            let label = format!("{label0}, boundary {done}");
            assert_eq!(again.plan.status, Status::Ready, "{label}: {:#}", again.plan.to_json());
            let end = run_all(&again, &at).unwrap_or_else(|e| panic!("{label}: {e}\n{:#}", again.plan.to_json()));
            converged_on(&end, &r13.short()).unwrap_or_else(|e| panic!("{label}: {e}"));
            assert!(end.instances.iter().all(|i| !i.drained), "{label}: nothing is left drained");
        }
    }
}
