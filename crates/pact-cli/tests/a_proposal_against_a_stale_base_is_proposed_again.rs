//! A proposal against a stale base (plan §5): when the deployment has moved
//! since the proposal was made, `pact propose --accept` lands nothing and
//! says to propose again, naming the head; with the base's fields at hand,
//! a patch whose path the head also changed is proposed again naming that
//! path, and one on a path the head did not touch but that is not `tuned`
//! or `free` there is proposed again too.
//!
//! Mutation, measured: skipping the tuned/free check on the moved head (the
//! patch then merges onto a path its owner now decides) fails this test.

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::ir::Level;
use pact_ir::optimise::{self, Ledger, Objective, Outcome};
use pact_ir::rewrite::Into;
use serde_json::json;

#[test]
fn the_command_line_proposes_again_against_a_moved_head() {
    let f = fixture("stale");
    let out = proposals(&f, &[]);
    let p = proposal(&out, "keep-a-floor");
    let head = format!("sha256:{}@{}", "1".repeat(64), p["base"]["lock"].as_str().unwrap());
    let (dep, obs) = (f.dep(), f.obs());
    let run = propose(&[&dep, "--observed", &obs, "--accept", p["id"].as_str().unwrap(), "--head", &head]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("propose again"), "{}", run.stdout);
    assert!(run.stdout.contains(&head), "names the head: {}", run.stdout);
}

#[test]
fn a_moved_or_owned_path_is_proposed_again_naming_it() {
    let f = fixture("stale-lib");
    let c = checked(&f.utf8());
    let base_ir = ir(&c);
    let base = revision(&c);
    let floor = candidate("keep-a-floor", Level::L3, Into::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-least": 2}}}}));
    let p = optimise::propose(&base_ir, &c.catalogue(), &[floor], &Objective::default(), &Ledger::default(), 0).remove(0);

    // Someone moved the same path, by hand, and decided it themselves.
    let text = f.deployment_text();
    std::fs::write(
        f.deployment.join("deployment.yaml"),
        text.replacen("together: {at-least: 1, at-most: 4", "together: {at-least: 3, at-most: 4", 1),
    )
    .unwrap();
    let head_c = checked(&f.utf8());
    let head = ir(&head_c).key;
    match optimise::accept_onto(&p, &base, &head, &evidence(&head_c), &Ledger::default(), 0) {
        Outcome::ProposeAgain { why } => assert!(why.contains("`replicas.pools.together.at-least`"), "{why}"),
        other => panic!("{:#}", other.to_json()),
    }

    // The path untouched, but no longer tuned in the head.
    std::fs::write(
        f.deployment.join("deployment.yaml"),
        text.replacen("  replicas.pools.together.at-least:\n    how: tuned\n    law: target-track\n    within: [1, 3]\n", "", 1),
    )
    .unwrap();
    let head_c = checked(&f.utf8());
    let head = ir(&head_c).key;
    match optimise::accept_onto(&p, &base, &head, &evidence(&head_c), &Ledger::default(), 0) {
        Outcome::ProposeAgain { why } => assert!(why.contains("replicas.pools.together.at-least") && why.contains("not decided"), "{why}"),
        other => panic!("{:#}", other.to_json()),
    }
}
