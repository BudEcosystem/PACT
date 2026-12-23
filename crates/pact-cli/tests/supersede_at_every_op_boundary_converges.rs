//! docs/102 §15 test 17: superseding at every op boundary of §8.3's surge
//! plan converges (§8.5: "the new plan starts from observed state").
//!
//! r12 → r13 is planned as a surge (eight devices spare). For every boundary
//! of that plan — before each op, and between each step of its ramp — the
//! ops before it are simulated, the state written back as an observed state
//! with r13's plan in flight, and r14 (r13 with its writers' graph capture
//! changed) is planned from THAT state. Each r14 plan is ready (it supersedes
//! r13's at its next op), and run op by op from that state it keeps every
//! invariant at every step and ends with every unit at r14 and all traffic
//! on it — whatever r12 and r13 units the boundary left behind.
//!
//! The same holds of r12 → r13's interleaved plan on the full site (no
//! device free), superseded by r14 at every boundary, its drained r12 units
//! included: they are taken over by r14's rebuilds.
//!
//! Mutation, measured: leaving drained units out of what a rebuild takes
//! over (`reclaimable` empty in `change/plan.rs`) fails
//! `every_boundary_of_the_interleaved_plan_converges_on_r14`. Reading the in-flight plan's intent instead of what
//! is observed (`State::read` in `change/simulate.rs` dropping every unit not
//! at the in-flight revision, as if r13's plan had finished) fails
//! `every_boundary_converges_on_r14`. The negative control below makes the
//! same mistake by hand — r14 planned from r13's intent, run from what is
//! really observed — and holds that it does not converge, so the test
//! cannot pass by converging trivially.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::{OpKind, Status};
use plan_live::*;
use support::running;

/// Every boundary of `ops`: `(ops done, step of the next op)`.
fn boundaries(planned: &Planned) -> Vec<(usize, Option<usize>)> {
    let mut out = Vec::new();
    for (i, op) in planned.plan.ops.iter().enumerate() {
        out.push((i, None));
        if op.op == OpKind::ShiftSplit {
            for s in 0..op.steps.len().saturating_sub(1) {
                out.push((i, Some(s)));
            }
        }
    }
    out.push((planned.plan.ops.len(), None));
    out
}

#[test]
fn every_boundary_converges_on_r14() {
    let (root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let older = plan_of(&mut r13, &observed);
    assert_eq!(older.plan.status, Status::Ready);
    let mut r14 = compile_as(&root, &r14_text());
    assert_ne!(r14.short(), r13.short());
    let all = boundaries(&older);
    assert!(all.len() >= older.plan.ops.len() + 3, "the ramp's steps are boundaries too");
    for (done, step) in all {
        let at = boundary(&older, &observed, done, step);
        let newer = plan_of(&mut r14, &at);
        let label = format!("boundary {done}{}", step.map_or_else(String::new, |s| format!(" step {s}")));
        assert_eq!(newer.plan.status, Status::Ready, "{label}: {:#}", newer.plan.to_json());
        assert!(
            newer.plan.flags.iter().any(|f| f.starts_with(&format!("supersedes:{}", r13.short()))),
            "{label}: {:?}",
            newer.plan.flags
        );
        let end = run_all(&newer, &at).unwrap_or_else(|e| panic!("{label}: {e}\n{:#}", newer.plan.to_json()));
        converged_on(&end, &r14.short()).unwrap_or_else(|e| panic!("{label}: {e}\n{:#}", newer.plan.to_json()));
    }
}

#[test]
fn every_boundary_of_the_interleaved_plan_converges_on_r14() {
    let (root, r12, mut r13) = r12_r13();
    let observed = full(&r12);
    let older = plan_of(&mut r13, &observed);
    assert_eq!(older.plan.status, Status::Ready);
    assert!(older.plan.ops.iter().any(|o| o.op == OpKind::Drain));
    let mut r14 = compile_as(&root, &r14_text());
    for (done, step) in boundaries(&older) {
        let at = boundary(&older, &observed, done, step);
        let newer = plan_of(&mut r14, &at);
        let label = format!("boundary {done}{}", step.map_or_else(String::new, |s| format!(" step {s}")));
        assert_eq!(newer.plan.status, Status::Ready, "{label}: {:#}", newer.plan.to_json());
        let end = run_all(&newer, &at).unwrap_or_else(|e| panic!("{label}: {e}\n{:#}", newer.plan.to_json()));
        converged_on(&end, &r14.short()).unwrap_or_else(|e| panic!("{label}: {e}\n{:#}", newer.plan.to_json()));
    }
}

/// The negative control: a plan of r14 made from r13's intent (r13 at its
/// floors, nothing else), run from what is really observed after r13's
/// build, leaves r12's units behind.
#[test]
fn a_plan_from_the_older_intent_would_not_converge() {
    let (root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let older = plan_of(&mut r13, &observed);
    let built = older.plan.ops.iter().position(|o| o.op == OpKind::Verify).unwrap();
    let at = boundary(&older, &observed, built, None);
    let mut r14 = compile_as(&root, &r14_text());
    let intent = running(&r13.rd, &r13.lock, &[("gpu-80g", 2, 16)]);
    let from_intent = plan_of(&mut r14, &intent);
    let mut wrong = from_intent;
    wrong.ctx = plan_of(&mut r14, &at).ctx;
    let end = run_all(&wrong, &at);
    assert!(end.is_err() || end.as_ref().is_ok_and(|s| converged_on(s, &r14.short()).is_err()), "planning from intent converged");
}
