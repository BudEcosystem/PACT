//! A binding may serve one of an agent's loops as one forked request
//! (`served-as:`, docs/101 §7.4; docs/102 §5.4 (9); plan of phases 5-6 D2)
//! only of a deployment that serves the agent's model (the row's
//! `served-by`) and forks where its route starts:
//! `serving/a-served-loop-on-a-deployment-that-does-not-fork` (plan §5, "a
//! served loop on a deployment that does not fork").
//!
//! Fixture: `tests/trees/serving-pushdown`'s `bindings/solver-desk.yaml`,
//! whose loop is served by `votes`.
//!
//! Mutation, measured: admitting a deployment that passes either test (not
//! both: `forks_at_start || serves`) fails
//! `a_deployment_that_does_not_fork_cannot_serve_a_loop`,
//! `a_fork_after_the_start_is_not_a_served_loop` and
//! `a_deployment_that_does_not_serve_the_model_cannot_serve_its_loop`.

mod serving_support;

use serving_support::*;

const BINDING: &str = "bindings/solver-desk.yaml";
const RULE: &str = "serving/a-served-loop-on-a-deployment-that-does-not-fork";

#[test]
fn a_deployment_that_forks_at_its_start_serves_the_loop() {
    assert_clean(&check_with(&["--deny-warnings"], tree("serving-pushdown")));
}

#[test]
fn a_deployment_that_does_not_fork_cannot_serve_a_loop() {
    let path = edited("serving-pushdown", BINDING, "deployment: votes", "deployment: extraction");
    let out = check(&path);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("does not fork"), "{}", out.stdout);
}

#[test]
fn a_fork_after_the_start_is_not_a_served_loop() {
    // width-allocator forks, but one step after its start.
    let path = edited("serving-pushdown", BINDING, "deployment: votes", "deployment: width-allocator");
    assert_refused(&check(&path), RULE);
}

#[test]
fn a_deployment_that_does_not_serve_the_model_cannot_serve_its_loop() {
    let path = edited(
        "serving-pushdown",
        "catalog.yaml",
        "      - runtime: fork-engine\n        deployment: votes\n",
        "",
    );
    let out = check(&path);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("does not serve 'solver-model-a'"), "{}", out.stdout);
}
