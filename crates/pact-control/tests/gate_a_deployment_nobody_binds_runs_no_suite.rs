//! A change of a deployment no workspace is bound to — directly or through a
//! fallback — has no suite to run, so no gate: the facts are still given as
//! reasons, with why nothing runs (docs/101 §7.1: the suites of the
//! workspaces *bound to that model*). The key is `None`: nothing to file.
//!
//! Mutation measured: keeping the table's gate when nobody is bound (the
//! `in_play.is_empty()` branch of `decide.rs` dropped) fails
//! `quantising_what_nobody_binds_is_not_gated` (need full, verdict missing:
//! a plan held forever for nobody).

mod gate_scene;
mod support;

use gate_scene::*;
use pact_control::gate::{GateNeed, VerdictState};

#[test]
fn quantising_what_nobody_binds_is_not_gated() {
    let fp8 = "    models: [chat-model-a]\n    precision: {weights: fp8}\n";
    let s = Scene::of("chat-a", &[], &[(CHAT_A, "    models: [chat-model-a]\n", fp8)]);
    let d = s.decide();
    assert_eq!((d.need, d.dark, d.verdict.clone()), (GateNeed::None, false, VerdictState::NotNeeded), "{:#}", d.to_json());
    assert!(d.bound.is_empty() && d.key.is_none());
    assert!(d.reasons.iter().any(|r| r.starts_with("class-worsens: ")), "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.contains("no workspace is bound to what `chat-a` serves")), "{:#}", d.to_json());
}
