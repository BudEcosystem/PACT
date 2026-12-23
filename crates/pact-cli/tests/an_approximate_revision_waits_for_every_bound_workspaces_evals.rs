//! doc 101 §12 test 10 and §11 phase 4's acceptance: **a revision that
//! quantises the writers' weights is held until the refund desk's suite
//! passes** (docs/101 §7.1; docs/102 §6.11, §8.2, §10 "an FP8 swap changes
//! answers").
//!
//! `tests/trees/serving-gate` binds the refund desk's three agents to
//! `chat-model-b`; r1 of `chat-b-pd` (the worked deployment) runs; r2 holds
//! the writers' weights in `fp8`, so `write-answer` is derived `approximate`.
//! The catalogue checks clean — the checker is not what holds it. The gate is
//! the full suite, **dark**, and the plan is held at its gate, naming
//! `refund-desk`, before any shift. A verdict filed under the computed key
//! (a simulated run) that says the suite passed lets the plan reach its
//! shifts; one that says it failed holds it, the refund desk's own report
//! naming its failed cases; a changed suite makes the verdict stale.
//!
//! Mutation measured: "apply it when the catalogue checks" — making
//! `gate::decide::decide` answer `GateNeed::None` for a catalogue that
//! checks — fails all four tests (need none, no gate op, status ready);
//! reading `passed:` as always yes fails
//! `a_failed_run_holds_and_names_its_cases_to_its_owner`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::change::{OpKind, Plan, Status};
use pact_control::gate::{GateNeed, VerdictState};

/// The index of the first op of `kind`.
fn first(plan: &Plan, kind: OpKind) -> Option<usize> {
    plan.ops.iter().position(|o| o.op == kind)
}

/// Every shift comes after the dark gate.
fn gate_before_every_shift(plan: &Plan) {
    let gate = first(plan, OpKind::Gate).unwrap_or_else(|| panic!("no gate op:\n{:#}", plan.to_json()));
    assert!(plan.ops[gate].dark, "the gate is dark:\n{:#}", plan.to_json());
    for (i, o) in plan.ops.iter().enumerate() {
        if o.op == OpKind::ShiftSplit {
            assert!(i > gate, "{} shifts before the gate:\n{:#}", o.id, plan.to_json());
        }
    }
}

#[test]
fn an_fp8_swap_is_held_dark_at_the_gate_naming_the_refund_desk() {
    let mut s = Scene::fp8();
    // The catalogue checks clean (Scene asserts it): the checker does not hold it.
    let d = s.decide();
    assert_eq!(d.need, GateNeed::Full, "{:#}", d.to_json());
    assert!(d.dark, "{:#}", d.to_json());
    assert!(d.refusals.is_empty(), "{:#}", d.to_json());
    let reasons = d.reasons.join("\n");
    assert!(reasons.contains("class-worsens: `write-answer` answers `exact-up-to-numerics`"), "{reasons}");
    assert!(reasons.contains("compute-precision-changes: pool `writers`"), "{reasons}");
    assert_eq!(d.bound, vec!["refund-desk".to_string()]);
    assert_eq!(d.verdict, VerdictState::Missing);
    assert_eq!(d.held.iter().map(|h| h.workspace.as_str()).collect::<Vec<_>>(), vec!["refund-desk"]);
    assert_eq!(d.reachable_before, vec!["chat-model-b".to_string()]);
    assert_eq!(d.reachable_after, vec!["chat-model-b".to_string()]);

    let plan = s.plan(&d);
    gate_before_every_shift(&plan);
    let gate = &plan.ops[first(&plan, OpKind::Gate).unwrap()];
    match &plan.status {
        Status::Held { at, why } => {
            assert_eq!(at, &gate.id, "held at its gate:\n{:#}", plan.to_json());
            assert!(why.contains("refund-desk"), "{why}");
        }
        other => panic!("{other:?}:\n{:#}", plan.to_json()),
    }
}

#[test]
fn a_passing_run_under_the_key_lets_the_plan_reach_its_shifts() {
    let mut s = Scene::fp8();
    let key = s.key();
    s.verdict("r2-refund-desk", &key, "full", true, &[("refund-desk", true, &[])]);
    let d = s.decide();
    assert_eq!(d.verdict, VerdictState::Passed, "{:#}", d.to_json());
    assert!(d.held.is_empty(), "{:#}", d.to_json());
    assert_eq!(d.key.as_ref().map(|k| k.digest.clone()), Some(key.digest.clone()), "filing a verdict moves no key");
    let plan = s.plan(&d);
    assert_eq!(plan.status, Status::Ready, "{:#}", plan.to_json());
    gate_before_every_shift(&plan);
    assert!(first(&plan, OpKind::ShiftSplit).is_some(), "{:#}", plan.to_json());
}

#[test]
fn a_failed_run_holds_and_names_its_cases_to_its_owner() {
    let mut s = Scene::fp8();
    let key = s.key();
    s.verdict("r2-refund-desk", &key, "full", true, &[("refund-desk", false, &["fraud-signal", "outside-window"])]);
    let d = s.decide();
    assert_eq!(
        d.verdict,
        VerdictState::Failed {
            workspaces: vec!["refund-desk".to_string()]
        }
    );
    // Anyone's report: held, and no case.
    let h = &d.held[0];
    assert_eq!((h.workspace.as_str(), h.why.as_str(), h.scoped), ("refund-desk", "held", true));
    assert!(h.failed.is_empty());
    assert!(!d.to_json().to_string().contains("fraud-signal"));
    // The refund desk's own report: its cases, and what is recommended.
    let own = s.report("refund-desk");
    let h = &own.held[0];
    assert_eq!(h.failed, vec!["fraud-signal".to_string(), "outside-window".to_string()]);
    assert!(!h.scoped);
    assert!(h.why.contains("2 of 6 cases failed") && h.why.contains("keep it on"), "{}", h.why);
    let plan = s.plan(&d);
    assert!(matches!(&plan.status, Status::Held { why, .. } if why.contains("refund-desk")), "{:#}", plan.to_json());
}

#[test]
fn a_changed_suite_makes_the_verdict_stale() {
    let mut s = Scene::fp8();
    let key = s.key();
    s.verdict("r2-refund-desk", &key, "full", true, &[("refund-desk", true, &[])]);
    // The refund desk's suite is edited after the run: its binding records the new digest.
    s.edit(BINDING, "  digest: \"sha256:5dec", "  digest: \"sha256:6dec");
    let d = s.decide();
    match &d.verdict {
        VerdictState::Stale { why } => assert!(why.contains("the suite of `refund-desk` changed"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_ne!(d.key.as_ref().unwrap().digest, key.digest);
    let plan = s.plan(&d);
    assert!(matches!(&plan.status, Status::Held { why, .. } if why.contains("stale")), "{:#}", plan.to_json());
}
