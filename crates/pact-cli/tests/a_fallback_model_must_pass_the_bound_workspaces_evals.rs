//! doc 101 §12 test 24: **a fallback model must pass the bound workspaces'
//! evals** (§4.11j; docs/102 §6.11 "a fallback model is added: full suite,
//! dark"). A fallback is a second binding: a workspace whose calls could
//! reach a fallback no verdict covers holds the change
//! (`serving/a-fallback-the-evals-never-saw`).
//!
//! The help desk is bound to `chat-model-a` (`chat-a`). Two ways its calls
//! reach a model it was never gated on:
//!
//! - `chat-a`'s callers gain a fallback to `chat-model-b`: the change of
//!   `chat-a` is gated full and dark, held for the help desk, naming the
//!   fallback, until a run under the key passes;
//! - `chat-a`'s callers already fall back to `chat-model-b`, and `chat-b-pd`
//!   quantises its writers: the help desk is bound to that change too,
//!   through the fallback, beside the refund desk; a run in which only the
//!   refund desk passed holds it for the help desk.
//!
//! Mutation measured: "send a workspace's calls to a fallback it never
//! passed on" — leaving workspaces bound through a fallback out of
//! `bound::bound` — fails `a_quantised_fallback_holds_for_the_workspaces_that_fall_back_to_it`
//! (the help desk is not bound; the verdict passes).

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::change::Status;
use pact_control::gate::decide::FALLBACK_UNSEEN;
use pact_control::gate::{GateNeed, VerdictState};

#[test]
fn a_fallback_added_is_held_until_the_bound_workspace_passes_on_it() {
    let bind = help_desk("chat-model-a", 4);
    let fb = falls_back("0.05");
    let b = ("bindings/help-desk.yaml", "", bind.as_str());
    let mut s = Scene::of("chat-a", &[b], &[b, (CHAT_A, "route:\n", &fb)]);
    s.pass_running();
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Full, true), "{:#}", d.to_json());
    assert_eq!(d.verdict, VerdictState::Missing);
    let h = d.held.iter().find(|h| h.workspace == "help-desk").expect("held for the help desk");
    assert!(h.why.contains("may now fall back to `chat-model-b`") && h.why.contains(FALLBACK_UNSEEN), "{}", h.why);
    assert!(d.reasons.iter().any(|r| r.starts_with(FALLBACK_UNSEEN)), "{:#}", d.to_json());
    assert!(matches!(&s.plan(&d).status, Status::Held { why, .. } if why.contains("help-desk")));
    let key = s.key();
    s.verdict("chat-a-r2", &key, "full", true, &[("help-desk", true, &[])]);
    let d = s.decide();
    assert_eq!(d.verdict, VerdictState::Passed, "{:#}", d.to_json());
    assert!(d.held.is_empty());
}

#[test]
fn a_quantised_fallback_holds_for_the_workspaces_that_fall_back_to_it() {
    let bind = help_desk("chat-model-a", 4);
    let fb = falls_back("0.05");
    let both = [("bindings/help-desk.yaml", "", bind.as_str()), (CHAT_A, "route:\n", fb.as_str())];
    let mut running = vec![FP8];
    running.extend_from_slice(&both);
    let mut s = Scene::new(&running, &both);
    let d = s.decide();
    assert_eq!(d.bound, vec!["help-desk".to_string(), "refund-desk".to_string()], "{:#}", d.to_json());
    assert_eq!(d.need, GateNeed::Full);
    // A run in which only the refund desk was asked.
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("refund-desk", true, &[])]);
    let d = s.decide();
    assert_eq!(d.verdict, VerdictState::Failed { workspaces: vec!["help-desk".to_string()] }, "{:#}", d.to_json());
    let reason = d.reasons.iter().find(|r| r.starts_with(FALLBACK_UNSEEN)).expect("the rule is named");
    assert!(reason.contains("`chat-a`") && reason.contains("`chat-model-b`"), "{reason}");
    // The help desk's own report says how its calls reach the change.
    let own = s.report("help-desk");
    let h = own.held.iter().find(|h| h.workspace == "help-desk").unwrap();
    assert!(h.why.contains("falls back") || h.why.contains("fall back"), "{}", h.why);
    assert!(h.why.contains(FALLBACK_UNSEEN), "{}", h.why);
    s.verdict("r2", &key, "full", true, &[("help-desk", true, &[]), ("refund-desk", true, &[])]);
    assert_eq!(s.decide().verdict, VerdictState::Passed);
}
