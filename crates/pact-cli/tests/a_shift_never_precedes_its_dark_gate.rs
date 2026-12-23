//! docs/102 §15 test 15: a shift never precedes its dark gate (§8.2, "gate
//! placement is typed").
//!
//! When the gate is dark — the answers may worsen, or the models change —
//! the plan is `build → verify → gate (dark) → shift`: the bound suites run
//! against built, unrouted pools, and no traffic moves before. With room
//! beside the old pools that is a surge; on a full site the planner builds a
//! **reduced dark unit** (one unit of each new pool) from drained old units
//! first. A gate whose verdict is not in holds the plan at the gate, never at
//! a shift. `dag::check` refuses any plan where a shift to the target is not
//! after its dark gate (`serving/a-shift-before-its-gate`).
//!
//! The gate decision is written here (S9's `gate::decide` decides it in the
//! product; this test is of where the planner puts it).
//!
//! Mutation, measured: ordering the dark gate after the first shift in
//! `Builder::surge` (`change/plan.rs`) refuses every dark surge with
//! `serving/a-shift-before-its-gate` and fails
//! `a_dark_gate_goes_before_any_shift_with_room_to_spare`,
//! `a_verdict_not_in_holds_the_plan_at_the_gate` and
//! `a_shift_moved_before_its_gate_is_refused`; dropping the dark gate fails
//! the same three; letting `dag::check` skip the gate rule fails
//! `a_shift_moved_before_its_gate_is_refused`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::dag::{A_SHIFT_BEFORE_ITS_GATE, ancestors, check};
use pact_control::change::{OpKind, Plan, PlanKind, Status};
use pact_control::gate::{GateDecision, GateNeed, VerdictState};
use plan_live::*;

fn dark(verdict: VerdictState) -> GateDecision {
    GateDecision {
        need: GateNeed::Full,
        dark: true,
        reasons: vec!["class-worsens".to_string()],
        verdict,
        ..GateDecision::default()
    }
}

/// Every shift to the target has a dark gate before it.
fn every_shift_after_a_dark_gate(p: &Plan) {
    let mut shifts = 0;
    for (i, op) in p.ops.iter().enumerate().filter(|(_, o)| o.op == OpKind::ShiftSplit) {
        shifts += 1;
        let up = ancestors(&p.ops, i);
        assert!(
            up.iter().any(|j| p.ops[*j].op == OpKind::Gate && p.ops[*j].dark),
            "{} shifts before the dark gate:\n{:#}",
            op.id,
            p.to_json()
        );
    }
    assert!(shifts > 0);
}

#[test]
fn a_dark_gate_goes_before_any_shift_with_room_to_spare() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_with_gate(&mut r13, &spare(&r12), Some(dark(VerdictState::Passed))).plan;
    assert_eq!(p.status, Status::Ready, "{:#}", p.to_json());
    assert_eq!(p.kind, PlanKind::Surge);
    let words: Vec<&str> = p.ops.iter().map(|o| o.op.word()).collect();
    assert_eq!(words, vec!["reserve", "build-pool", "verify", "gate", "shift-split", "shift-split", "retire", "release"]);
    assert_eq!(p.ops[3].gate, Some(GateNeed::Full));
    every_shift_after_a_dark_gate(&p);
    assert!(check(&p).is_empty());
}

#[test]
fn on_a_full_site_a_reduced_dark_unit_is_gated_before_any_shift() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = full(&r12);
    let planned = plan_with_gate(&mut r13, &observed, Some(dark(VerdictState::Passed)));
    let p = &planned.plan;
    assert_eq!(p.kind, PlanKind::Interleaved, "{:#}", p.to_json());
    assert!(p.flags.iter().any(|f| f == "reduced-dark-unit"), "{:?}", p.flags);
    let gate = p.ops.iter().position(|o| o.op == OpKind::Gate).unwrap();
    let dark_unit = &p.ops[..gate].iter().find(|o| o.op == OpKind::Rebuild).unwrap().units;
    assert_eq!(dark_unit.len(), 2, "one reader and one writer: {dark_unit:?}");
    every_shift_after_a_dark_gate(p);
    let end = run_all(&planned, &observed).unwrap();
    converged_on(&end, &r13.short()).unwrap();
}

#[test]
fn a_verdict_not_in_holds_the_plan_at_the_gate() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_with_gate(&mut r13, &spare(&r12), Some(dark(VerdictState::Missing))).plan;
    let gate = p.ops.iter().find(|o| o.op == OpKind::Gate).unwrap();
    match &p.status {
        Status::Held { at, why } => {
            assert_eq!(at, &gate.id);
            assert!(why.contains("missing"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    let failed = plan_with_gate(
        &mut r13,
        &spare(&r12),
        Some(GateDecision {
            held: vec![pact_control::gate::WorkspaceHold {
                workspace: "refund-desk".to_string(),
                why: "two cases failed".to_string(),
                failed: vec!["03-partial".to_string()],
                scoped: false,
            }],
            ..dark(VerdictState::Failed {
                workspaces: vec!["refund-desk".to_string()],
            })
        }),
    )
    .plan;
    assert!(matches!(&failed.status, Status::Held { why, .. } if why.contains("refund-desk")), "{:?}", failed.status);
}

#[test]
fn a_shift_moved_before_its_gate_is_refused() {
    let (_root, r12, mut r13) = r12_r13();
    let mut p = plan_with_gate(&mut r13, &spare(&r12), Some(dark(VerdictState::Passed))).plan;
    // The first shift waits for the verify, not the gate; the gate for it.
    let (gate, shift) = (3, 4);
    assert_eq!((p.ops[gate].op, p.ops[shift].op), (OpKind::Gate, OpKind::ShiftSplit));
    let verify_id = p.ops[gate - 1].id.clone();
    p.ops[shift].after = vec![verify_id];
    let refused = check(&p);
    assert!(refused.iter().any(|r| r.rule == A_SHIFT_BEFORE_ITS_GATE), "{refused:?}");
    // A gate that is not dark places no such order.
    p.gate.dark = false;
    assert!(check(&p).iter().all(|r| r.rule != A_SHIFT_BEFORE_ITS_GATE));
}
