//! docs/102 §6.11 ("a workspace newly bound to a model, or a changed suite:
//! that key's run; until it passes, that binding is served only by
//! revisions whose verdict covers it") and §10 "a new binding after the
//! verdict".
//!
//! r1 of `chat-b-pd` runs, gated for the refund desk. The help desk is then
//! bound to `chat-model-b`. A change that by itself needs no eval run (a
//! count) now needs the new binding's run: the verdict that covered r1 does
//! not cover the help desk. And a verdict filed for r2 before the help desk
//! was bound is stale once it is, naming the help desk.
//!
//! Mutation measured: leaving the bound set and the suites out of the key
//! (`key::compute` over no workspace) fails both tests; never deciding
//! `newly-bound-or-suite-changed` (no workspace ever uncovered) fails
//! `a_count_change_after_a_new_binding_runs_that_bindings_key`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::change::Status;
use pact_control::gate::{GateNeed, VerdictState};

const MORE_WRITERS: (&str, &str, &str) = (TARGET, "writers: {at-least: 1, at-most: 16", "writers: {at-least: 2, at-most: 16");

#[test]
fn a_count_change_after_a_new_binding_runs_that_bindings_key() {
    let mut s = Scene::new(&[FP8], &[FP8, MORE_WRITERS]);
    s.pass_running();
    assert_eq!(s.decide().need, GateNeed::None, "gated, and only a count moves");
    s.write("bindings/help-desk.yaml", &help_desk("chat-model-b", 4));
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Full, false), "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.starts_with("newly-bound-or-suite-changed: ") && r.contains("`help-desk`") && !r.contains("`refund-desk`")), "{:#}", d.to_json());
    assert_eq!(d.bound, vec!["help-desk".to_string(), "refund-desk".to_string()]);
    assert_eq!(d.verdict, VerdictState::Missing);
    let plan = s.plan(&d);
    assert!(matches!(&plan.status, Status::Held { why, .. } if why.contains("help-desk")), "{:#}", plan.to_json());
    // Its run, filed under the key, lets it through.
    let key = s.key();
    s.verdict("r2", &key, "full", false, &[("help-desk", true, &[]), ("refund-desk", true, &[])]);
    assert_eq!(s.decide().verdict, VerdictState::Passed);
}

#[test]
fn a_verdict_filed_before_a_binding_is_stale_after_it() {
    let mut s = Scene::fp8();
    let before = s.key();
    s.verdict("r2", &before, "full", true, &[("refund-desk", true, &[])]);
    assert_eq!(s.decide().verdict, VerdictState::Passed);
    s.write("bindings/help-desk.yaml", &help_desk("chat-model-b", 4));
    let d = s.decide();
    match &d.verdict {
        VerdictState::Stale { why } => assert!(why.contains("`help-desk` is bound now and was not when it ran"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_ne!(d.key.unwrap().bound_set, before.bound_set);
}
