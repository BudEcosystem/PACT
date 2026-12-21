//! `pact plan-change` is a command with inputs it cannot do without: misuse
//! exits 2 with one diagnostic and nothing on stdout; an input that does not
//! read, or does not match, exits 1.
//!
//! - no deployment folder, no `--observed`, no `--target`, a target the
//!   catalogue has no record of, an observed file that is not there → 2;
//! - the deployment's lock is stale (r13 written over r12's lock) → 1, with
//!   `serving/a-stale-lock`, as `pact compile` refuses it;
//! - an observed state that does not decode, that is of another deployment,
//!   or whose running revision names a compile file that is not there → 1.
//!
//! Mutation, measured: skipping the deployment check in
//! `serving/plan_change.rs` fails
//! `an_observed_state_of_another_deployment_is_refused`; not reading a
//! running revision's `file:` fails
//! `an_observed_state_that_does_not_read_is_refused`. The stale lock is
//! `compile_one`'s refusal (shared with `pact compile`), held here so the
//! command never plans from a revision its lock no longer names.

mod pact_plan_change_live;
mod serving_support;

use pact_plan_change_live::*;
use serving_support::*;

fn misused(args: &[&str], rule: &str) {
    let r = run_in(None, args);
    assert_eq!(r.code, 2, "{args:?}\n{}", r.stderr);
    assert_eq!(r.count(rule), 1, "{args:?}\n{}", r.stderr);
    assert!(r.stdout.is_empty(), "{args:?} printed {}", r.stdout);
}

#[test]
fn misuse_exits_two() {
    let sc = scene();
    let o = sc.observed("full.json", 8, 0);
    let dep = sc.dep();
    let root = sc.root.to_string_lossy().into_owned();
    misused(&["plan-change", &root, "--observed", &o, "--target", "lws"], "cli/plan-change-needs-a-deployment");
    misused(&["plan-change", &dep, "--target", "lws"], "cli/plan-change-needs-an-observed-state");
    misused(&["plan-change", &dep, "--observed", &o], "cli/no-such-target");
    misused(&["plan-change", &dep, "--observed", &o, "--target", "no-such"], "cli/no-such-target");
    misused(&["plan-change", &dep, "--observed", "no-such.json", "--target", "lws"], "cli/no-such-file");
}

#[test]
fn a_stale_lock_refuses_as_compile_does() {
    let sc = scene();
    let o = sc.observed("full.json", 8, 0);
    std::fs::write(sc.deployment.join("deployment.yaml"), sc.r13_text.replacen("writers: {at-least: 2, at-most: 6}", "writers: {at-least: 2, at-most: 5}", 1)).unwrap();
    let r = run_in(None, &["plan-change", &sc.dep(), "--observed", &o, "--target", "lws"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.count("serving/a-stale-lock") > 0, "{}", r.stderr);
    assert!(r.stdout.is_empty());
}

#[test]
fn an_observed_state_that_does_not_read_is_refused() {
    let sc = scene();
    let bad = sc.observed_dir.join("bad.json");
    std::fs::write(&bad, r#"{"observed-version": 1, "deployment": "chat-live", "taken-at": 1, "colour": "blue"}"#).unwrap();
    let r = run_in(None, &["plan-change", &sc.dep(), "--observed", &bad.to_string_lossy(), "--target", "lws"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.count("cli/an-observed-state-that-does-not-read") > 0, "{}", r.stderr);

    let o = sc.observed("full.json", 8, 0);
    std::fs::remove_file(sc.observed_dir.join("r12.json")).unwrap();
    let r = run_in(None, &["plan-change", &sc.dep(), "--observed", &o, "--target", "lws"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.stderr.contains("r12.json"), "{}", r.stderr);
}

#[test]
fn an_observed_state_of_another_deployment_is_refused() {
    let sc = scene();
    let o = sc.observed("full.json", 8, 0);
    let text = std::fs::read_to_string(&o).unwrap().replacen("\"deployment\": \"chat-live\"", "\"deployment\": \"chat-b-pd\"", 1);
    std::fs::write(&o, text).unwrap();
    let r = run_in(None, &["plan-change", &sc.dep(), "--observed", &o, "--target", "lws"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert_eq!(r.count("cli/an-observed-state-of-another-deployment"), 1, "{}", r.stderr);
}
