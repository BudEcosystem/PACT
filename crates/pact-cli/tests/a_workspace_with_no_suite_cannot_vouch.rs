//! docs/102 §15 test 24 and §6.11 "a workspace that cannot vouch": a bound
//! workspace with no suite, or fewer cases than the site's minimum, never
//! passes a gate by having nothing to fail. An approximate revision holds,
//! or applies only to a split that keeps that workspace's callers on the
//! previous revision; its author is told, in its agent's terms, how to take
//! part.
//!
//! Mutation measured: "pass a gate with zero cases" — dropping the
//! `cases < min` test from `decide.rs` so any suite vouches — fails
//! `a_suite_of_no_cases_never_passes` and
//! `fewer_cases_than_the_site_asks_cannot_vouch`; reading the minimum from the table
//! only (never the site's profile) fails
//! `fewer_cases_than_the_site_asks_cannot_vouch`; planning a split by
//! workspace as if every caller moved (no `split_not_carried` in
//! `change/plan.rs`) fails
//! `a_split_by_workspace_keeps_its_callers_back_and_lets_the_others_move`
//! (the plan was ready, and retired the revision the refund desk stays on).

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::change::Status;
use pact_control::change::plan::SPLIT_NOT_CARRIED;
use pact_control::gate::decide::CANNOT_VOUCH;
use pact_control::gate::{GateNeed, VerdictState};
use serde_json::json;

fn held_cannot_vouch(s: &mut Scene) {
    let d = s.decide();
    assert_eq!(d.need, GateNeed::Full);
    assert_eq!(d.cannot_vouch, vec!["refund-desk".to_string()], "{:#}", d.to_json());
    let h = d.held.iter().find(|h| h.workspace == "refund-desk").expect("held");
    assert_eq!(h.why, CANNOT_VOUCH);
    let plan = s.plan(&d);
    assert!(matches!(&plan.status, Status::Held { why, .. } if why.contains("cannot vouch: refund-desk")), "{:#}", plan.to_json());
}

#[test]
fn a_bound_workspace_with_no_suite_holds_an_approximate_revision() {
    let mut s = Scene::new(&[FP8], &[(BINDING, SUITE, "")]);
    held_cannot_vouch(&mut s);
    assert_eq!(s.key().suites["refund-desk"], "none");
}

#[test]
fn a_suite_of_no_cases_never_passes() {
    let mut s = Scene::new(&[FP8], &[(BINDING, "  cases: 6\n", "  cases: 0\n")]);
    let key = s.key();
    // A run with nothing to fail says it passed.
    s.verdict("r2", &key, "full", true, &[("refund-desk", true, &[])]);
    held_cannot_vouch(&mut s);
}

#[test]
fn fewer_cases_than_the_site_asks_cannot_vouch() {
    let mut s = Scene::new(&[FP8], &[("records/profiles/site.yaml", "runs:", "min-suite-cases: 10\nruns:")]);
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("refund-desk", true, &[])]);
    held_cannot_vouch(&mut s);
}

#[test]
fn a_split_by_workspace_keeps_its_callers_back_and_lets_the_others_move() {
    let mut s = Scene::new(&[FP8], &[(BINDING, SUITE, "")]);
    s.write("bindings/help-desk.yaml", &help_desk("chat-model-b", 4));
    let key = s.key();
    s.verdict("r2", &key, "full", true, &[("help-desk", true, &[])]);
    let d = s.decide();
    assert_eq!(d.verdict, VerdictState::Passed, "the help desk vouches: {:#}", d.to_json());
    assert_eq!(d.cannot_vouch, vec!["refund-desk".to_string()]);
    assert_eq!(d.split, Some(json!({"by": "workspace", "shares": {"help-desk": 1, "refund-desk": 0}})));
    // The split, written into the revision: the refund desk stays behind.
    s.edit(TARGET, "route:\n", "revision:\n  splits-traffic: {by: workspace, shares: {refund-desk: 0, help-desk: 1}}\nroute:\n");
    let key = s.key();
    assert_eq!(key.suites.keys().collect::<Vec<_>>(), vec!["help-desk"], "out of play, out of the key");
    s.verdict("r2-split", &key, "full", true, &[("help-desk", true, &[])]);
    let d = s.decide();
    assert_eq!(d.verdict, VerdictState::Passed, "{:#}", d.to_json());
    assert!(d.cannot_vouch.is_empty() && d.held.is_empty(), "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.contains("`refund-desk` stays on the previous revision")), "{:#}", d.to_json());
    // No op of the planner routes by caller identity: a plan would retire
    // the revision the refund desk is kept on, so it is refused rather than
    // move the refund desk onto a revision its suite never ran on.
    let p = s.plan(&d);
    assert_eq!(p.status, Status::Refused, "{:#}", p.to_json());
    assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [SPLIT_NOT_CARRIED], "{:#}", p.to_json());
    assert!(p.refusals[0].fact.contains("`refund-desk`"), "{}", p.refusals[0].fact);
}
