//! docs/102 §15 test 25 and §6.11: a routing or admission change that alters
//! the **set of models reachable** by a bound workspace, or the condition
//! choosing among them, runs the full suite on the new mix (§10 "a route
//! change changes answers").
//!
//! `chat-a` serves `chat-model-a`, and the help desk is bound to it. Its
//! callers may fall back to `chat-model-b` when more than a share of their
//! calls fail. Moving that threshold changes what chooses between the two
//! models: full suite, not dark (a measurement on the new mix). Adding the
//! fallback adds a model: full and dark. Moving a count changes neither.
//!
//! Mutation measured: "skip the gate for a split across two models" —
//! comparing only the set of reachable models in `facts.rs`, never what
//! chooses among them — fails `moving_what_chooses_between_two_models_is_gated`
//! (need none). Reading reachability from pools alone (fallbacks left out)
//! fails `a_new_fallback_model_is_gated_dark`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::gate::GateNeed;

fn scene(running: &[(&str, &str, &str)], target: &[(&str, &str, &str)]) -> Scene {
    let bind = help_desk("chat-model-a", 4);
    let mut r = vec![("bindings/help-desk.yaml", "", bind.as_str())];
    r.extend_from_slice(running);
    let mut t = vec![("bindings/help-desk.yaml", "", bind.as_str())];
    t.extend_from_slice(target);
    let mut s = Scene::of("chat-a", &r, &t);
    s.pass_running();
    s
}

#[test]
fn moving_what_chooses_between_two_models_is_gated() {
    let (low, high) = (falls_back("0.05"), falls_back("0.5"));
    let s = scene(&[(CHAT_A, "route:\n", &low)], &[(CHAT_A, "route:\n", &high)]);
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Full, false), "{:#}", d.to_json());
    assert_eq!(d.reachable_before, vec!["chat-model-a".to_string(), "chat-model-b".to_string()]);
    assert_eq!(d.reachable_after, d.reachable_before, "the same two models");
    assert!(d.reasons.iter().any(|r| r.starts_with("reachable-models-change: what chooses among")), "{:#}", d.to_json());
    assert_eq!(d.bound, vec!["help-desk".to_string()]);
}

#[test]
fn a_new_fallback_model_is_gated_dark() {
    let fb = falls_back("0.05");
    let s = scene(&[], &[(CHAT_A, "route:\n", &fb)]);
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Full, true), "{:#}", d.to_json());
    assert_eq!(d.reachable_before, vec!["chat-model-a".to_string()]);
    assert_eq!(d.reachable_after, vec!["chat-model-a".to_string(), "chat-model-b".to_string()]);
    let reasons = d.reasons.join("\n");
    assert!(reasons.contains("fallback-added: callers may now fall back to `chat-model-b`"), "{reasons}");
    assert!(reasons.contains("reachable-models-change:"), "{reasons}");
}

#[test]
fn a_count_beside_two_models_changes_nothing_reachable() {
    let fb = falls_back("0.05");
    let s = scene(&[(CHAT_A, "route:\n", &fb)], &[(CHAT_A, "route:\n", &fb), (CHAT_A, "at-most: 4,", "at-most: 6,")]);
    let d = s.decide();
    assert_eq!(d.need, GateNeed::None, "{:#}", d.to_json());
}
