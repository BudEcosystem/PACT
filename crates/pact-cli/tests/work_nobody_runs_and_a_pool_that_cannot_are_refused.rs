//! **Work nobody runs, and a pool that runs what it cannot, are refused**
//! (docs/101 §4.3, §8.1 rule 11).
//!
//! `can-run` is what a pool is started able to do and stays so for as long as
//! it runs; `runs` is what it does now, out of that. Two refusals follow:
//! `serving/work-nobody-runs`, a work the route reaches that is in no pool's
//! `runs` (a request that gets there has nothing to do it), and
//! `serving/a-pool-runs-what-it-cannot`, a `runs` entry outside `can-run`.
//! The schema already holds every name in both lists to the deployment's
//! `work:` (`names: ^work`); these are the two the schema cannot say. A pool
//! that leaves `can-run` out can run what it runs.
//!
//! The hole, measured before: both loaded clean.
//!
//! Mutation, measured: make `assignment` in `serving/topology.rs` treat every
//! work as run (the `any` over pools returning `true`) and
//! `work_the_route_reaches_and_no_pool_runs_is_refused` fails; skip the
//! `can-run` test and `a_pool_running_what_it_cannot_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-split";
const SPLIT: &str = "deployments/split/deployment.yaml";

#[test]
fn work_the_route_reaches_and_no_pool_runs_is_refused() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    can-run: [write-output]\n    runs: [write-output]\n",
        "    can-run: [write-output]\n    runs: []\n",
    ));
    let rule = "serving/work-nobody-runs";
    assert_refused(&said, rule);
    assert_eq!(said.count(rule), 1, "{}", said.stdout);
    assert!(
        said.stdout
            .contains("The route reaches 'write-output', and no pool runs it"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_pool_running_what_it_cannot_is_refused() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    can-run: [read-input]\n    runs: [read-input]\n",
        "    can-run: [read-input]\n    runs: [read-input, write-output]\n",
    ));
    let rule = "serving/a-pool-runs-what-it-cannot";
    assert_refused(&said, rule);
    assert_eq!(said.count(rule), 1, "{}", said.stdout);
    assert!(
        said.stdout
            .contains("The pool 'readers' runs 'write-output'"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_pool_that_leaves_can_run_out_can_run_what_it_runs() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (SPLIT, "    can-run: [read-input]\n", ""),
            (SPLIT, "    can-run: [write-output]\n", ""),
        ],
    )));
}
