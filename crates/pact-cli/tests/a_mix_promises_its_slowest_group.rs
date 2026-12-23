//! **A mix promises its slowest group** (docs/101 §4.11n, §8.1; acceptance
//! 25).
//!
//! A pool on `runs-on.alternatives: mix` runs members on several device
//! classes at once. What it can promise is what its slowest class keeps:
//! `replicas at-least × min(per-class figure)`, the figures published in
//! `measurements/<deployment>.yaml` `per-class`. And the route must choose
//! its members by load, not by a scorer that sends a request to the member
//! already holding its start — that member may be on the slow class. Both
//! are `serving/a-mix-promises-its-slowest`. Where no figure is published for
//! a class of the mix, nothing is decided.
//!
//! The fixture's pool runs at least two members on `gpu-80g` (64 sessions
//! each) and `gpu-48g` (20 each), and promises 40.
//!
//! The hole, measured before: nothing read `alternatives:` or `per-class`.
//!
//! Mutation, measured: taking the fastest class's figure (max for min)
//! fails `a_promise_above_the_slowest_class_is_refused`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, edited_all, tree};

const TREE: &str = "serving-mix";
const FILE: &str = "deployments/chat-mixed/deployment.yaml";
const RULE: &str = "serving/a-mix-promises-its-slowest";

#[test]
fn a_mix_chosen_by_load_promising_its_slowest_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_promise_above_the_slowest_class_is_refused() {
    let said = check(edited(
        TREE,
        FILE,
        "sessions-at-once-at-least: 40",
        "sessions-at-once-at-least: 41",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains(
            "on its slowest kind, 'gpu-48g', a member keeps 20 at once, so it can promise 40"
        ),
        "{}",
        said.stdout
    );
}

#[test]
fn a_mix_chosen_by_what_a_member_holds_is_refused() {
    let said = check(edited(
        TREE,
        FILE,
        "{scorer: load, at: mixed}",
        "{scorer: session-affinity, keeps: conversations, at: mixed}",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("scorer 'session-affinity'"),
        "{}",
        said.stdout
    );
}

#[test]
fn with_no_figure_for_a_class_nothing_is_decided() {
    let said = check(edited_all(
        TREE,
        &[
            (
                FILE,
                "sessions-at-once-at-least: 40",
                "sessions-at-once-at-least: 41",
            ),
            ("measurements/chat-mixed.yaml", "  gpu-48g: 20\n", ""),
        ],
    ));
    assert_clean(&said);
}

#[test]
fn one_class_at_a_time_is_not_a_mix() {
    let said = check(edited_all(
        TREE,
        &[
            (
                FILE,
                "sessions-at-once-at-least: 40",
                "sessions-at-once-at-least: 41",
            ),
            (FILE, "alternatives: mix", "alternatives: first-that-fits"),
        ],
    ));
    assert_clean(&said);
}
