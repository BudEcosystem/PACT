//! docs/102 §15 test 27 and §6.11: a verdict is keyed by (revision digest,
//! bound-set digest, suite digests, judge digests); a change to any part
//! invalidates it. Each part is moved in turn after a passing run of
//! `chat-b-pd` r2, and the verdict never passes again: stale, naming the
//! part, or missing when the revision itself moved.
//!
//! Mutation measured: "reuse a verdict after a suite changes" — finding a
//! verdict by its revision alone in `key::find` — fails
//! `a_changed_suite_makes_it_stale` and `a_changed_workspace_makes_it_stale`;
//! leaving the binding's digest out of the bound set fails
//! `a_changed_workspace_makes_it_stale`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::gate::VerdictState;

fn passed() -> Scene {
    let mut s = Scene::fp8();
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("refund-desk", true, &[])]);
    assert_eq!(s.decide().verdict, VerdictState::Passed);
    s
}

fn stale(s: &Scene) -> String {
    match s.decide().verdict {
        VerdictState::Stale { why } => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_changed_suite_makes_it_stale() {
    let mut s = passed();
    s.edit(BINDING, "  digest: \"sha256:5dec", "  digest: \"sha256:6dec");
    assert!(stale(&s).contains("the suite of `refund-desk` changed"));
}

#[test]
fn a_changed_workspace_makes_it_stale() {
    let mut s = passed();
    s.edit(BINDING, "digest: \"sha256:06ce", "digest: \"sha256:07ce");
    assert!(stale(&s).contains("its bound set differs"));
}

#[test]
fn a_new_workspace_makes_it_stale() {
    let mut s = passed();
    s.write("bindings/help-desk.yaml", &help_desk("chat-model-b", 4));
    assert!(stale(&s).contains("`help-desk` is bound now"));
}

#[test]
fn a_new_judge_makes_it_stale() {
    let mut s = passed();
    s.edit(BINDING, "judges: [qwen2.5-14b-instruct]", "judges: [qwen2.5-14b-instruct, chat-model-a]");
    assert!(stale(&s).contains("the judge `chat-model-a` grades now"));
}

#[test]
fn another_revision_has_no_verdict() {
    let mut s = passed();
    s.edit(TARGET, "writers: {at-least: 1, at-most: 16", "writers: {at-least: 2, at-most: 16");
    assert_eq!(s.decide().verdict, VerdictState::Missing);
}
