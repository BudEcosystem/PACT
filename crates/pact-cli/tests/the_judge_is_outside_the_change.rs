//! docs/102 §15 test 26 and §6.11 "the judge is outside the change": a
//! workspace whose judged rules are graded only by a model the change moves
//! would have the change grade itself — refused
//! (`serving/a-change-that-judges-itself`), unless a second judge served
//! elsewhere is named. The judge is in the key: a change to the deployment
//! that serves it makes a verdict stale.
//!
//! Mutation measured: "let a change upgrade its own judge" — dropping the
//! self-judging check from `decide.rs` — fails
//! `a_change_may_not_judge_itself`; leaving judges out of the key fails
//! `moving_the_judges_deployment_makes_the_verdict_stale`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::change::Status;
use pact_control::gate::VerdictState;
use pact_control::gate::decide::JUDGES_ITSELF;

const SELF_JUDGED: (&str, &str, &str) = (BINDING, "judges: [qwen2.5-14b-instruct]", "judges: [chat-model-b]");
const TWO_JUDGES: (&str, &str, &str) = (BINDING, "judges: [qwen2.5-14b-instruct]", "judges: [chat-model-a, chat-model-b]");
const JUDGE_A: (&str, &str, &str) = (BINDING, "judges: [qwen2.5-14b-instruct]", "judges: [chat-model-a]");

#[test]
fn a_change_may_not_judge_itself() {
    let mut s = Scene::new(&[FP8], &[SELF_JUDGED]);
    let d = s.decide();
    assert_eq!(d.refusals.len(), 1, "{:#}", d.to_json());
    let r = &d.refusals[0];
    assert_eq!(r.rule, JUDGES_ITSELF);
    assert!(r.fact.contains("`chat-model-b`") && r.fact.contains("refund-desk"), "{}", r.fact);
    assert_eq!(s.plan(&d).status, Status::Refused);
}

#[test]
fn a_second_judge_served_elsewhere_lets_it_through() {
    let s = Scene::new(&[FP8], &[TWO_JUDGES]);
    let d = s.decide();
    assert!(d.refusals.is_empty(), "{:#}", d.to_json());
    let key = d.key.unwrap();
    assert_eq!(key.judges.keys().collect::<Vec<_>>(), vec!["chat-model-a", "chat-model-b"]);
}

#[test]
fn moving_the_judges_deployment_makes_the_verdict_stale() {
    let mut s = Scene::new(&[FP8], &[TWO_JUDGES]);
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("refund-desk", true, &[])]);
    assert_eq!(s.decide().verdict, VerdictState::Passed);
    s.edit(CHAT_A, "at-most: 4,", "at-most: 6,");
    match s.decide().verdict {
        VerdictState::Stale { why } => assert!(why.contains("the judge `chat-model-a` changed"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_change_that_needs_no_run_has_no_judge_to_ask() {
    let mut s = Scene::new(&[FP8, SELF_JUDGED], &[FP8, SELF_JUDGED, (TARGET, "writers: {at-least: 1, at-most: 16", "writers: {at-least: 2, at-most: 16")]);
    s.pass_running();
    let d = s.decide();
    assert!(d.refusals.is_empty(), "{:#}", d.to_json());
}

/// The judge `chat-model-a` is served by `chat-a`, whose callers may fall
/// back to `chat-model-b`, which the change serves: a call to the judge can
/// be answered by the change, so it is inside the change's closure. Alone,
/// or beside `chat-model-b`, it refuses; a judge outside the closure lets
/// the change through.
#[test]
fn a_judge_whose_callers_fall_back_into_the_change_is_inside_it() {
    let fb = falls_back("0.05");
    let into = (CHAT_A, "route:\n", fb.as_str());
    for judges in [JUDGE_A, TWO_JUDGES] {
        let s = Scene::new(&[FP8, judges, into], &[judges, into]);
        let d = s.decide();
        assert_eq!(d.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [JUDGES_ITSELF], "{}: {:#}", judges.2, d.to_json());
    }
    let outside = (BINDING, "judges: [qwen2.5-14b-instruct]", "judges: [chat-model-a, qwen2.5-14b-instruct]");
    let s = Scene::new(&[FP8, outside, into], &[outside, into]);
    assert!(s.decide().refusals.is_empty(), "a judge outside the closure lets it through");
}
