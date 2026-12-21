//! docs/102 §6.11 ("reports are scoped: each workspace's owner sees its own
//! cases; others see `{workspace: held}`") and §10 "tenant data in a gate
//! report".
//!
//! The refund desk and the help desk are both bound to `chat-model-b`; r2
//! of `chat-b-pd` quantises its writers. A run fails cases of both. The
//! report anyone reads names both as held and no case; each desk's own
//! report gives it its own cases and the other only `held`. When only one
//! fails, the recommendation is a split by workspace that keeps it on the
//! previous revision while the other moves.
//!
//! Mutation measured: giving every held workspace its failed cases in every
//! report (the `own` test in `decide.rs` read as always true) fails
//! `each_owner_sees_its_own_cases_and_only_that_the_others_are_held`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::gate::VerdictState;
use serde_json::json;

fn both() -> Scene {
    Scene::new(&[FP8], &[("bindings/help-desk.yaml", "", &help_desk("chat-model-b", 4))])
}

#[test]
fn each_owner_sees_its_own_cases_and_only_that_the_others_are_held() {
    let mut s = both();
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("help-desk", false, &["late-reply"]), ("refund-desk", false, &["fraud-signal"])]);
    let anyone = s.decide().to_json().to_string();
    assert!(!anyone.contains("late-reply") && !anyone.contains("fraud-signal"), "{anyone}");
    for (own, other, case, theirs) in [("refund-desk", "help-desk", "fraud-signal", "late-reply"), ("help-desk", "refund-desk", "late-reply", "fraud-signal")] {
        let r = s.report(own);
        let mine = r.held.iter().find(|h| h.workspace == own).unwrap();
        assert_eq!((mine.failed.clone(), mine.scoped), (vec![case.to_string()], false));
        let them = r.held.iter().find(|h| h.workspace == other).unwrap();
        assert_eq!((them.why.as_str(), them.failed.is_empty(), them.scoped), ("held", true, true));
        let text = r.to_json().to_string();
        assert!(text.contains(case) && !text.contains(theirs), "{text}");
    }
}

#[test]
fn one_failing_desk_is_kept_back_by_a_split_while_the_other_moves() {
    let mut s = both();
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("help-desk", true, &[]), ("refund-desk", false, &["fraud-signal"])]);
    let d = s.decide();
    assert_eq!(d.verdict, VerdictState::Failed { workspaces: vec!["refund-desk".to_string()] });
    assert_eq!(d.split, Some(json!({"by": "workspace", "shares": {"help-desk": 1, "refund-desk": 0}})));
    assert_eq!(d.held.iter().map(|h| h.workspace.as_str()).collect::<Vec<_>>(), vec!["refund-desk"]);
}
