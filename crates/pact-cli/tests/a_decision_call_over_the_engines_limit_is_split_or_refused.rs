//! A call over the engine's limit is split or refused (docs/101 test 35,
//! §4.12b: `serving/more-per-call-than-the-engine-takes`).
//!
//! The hole: the load says how many questions a call carries, and the engine
//! record says how many it takes (`per-call-at-most`); each is correct alone.
//! A call over the limit is turned away by the engine at run time, unless the
//! route splits it. Measured before the rule, on
//! `tests/trees/serving-families`' `decision-a` with `questions: {at-most:
//! 100}` against the record's `questions: 64`: `OK — loaded cleanly`.
//!
//! Mutation, measured: in `load::too_much_per_call`, treat every value as
//! fitting and `a_hundred_questions_against_a_limit_of_64_is_refused` fails;
//! ignore `route.splits` and `a_split_at_the_limit_makes_it_fit` fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-families";
const DECISION: &str = "deployments/decision-a/deployment.yaml";
const RULE: &str = "serving/more-per-call-than-the-engine-takes";
const AT_MOST: &str = "questions: {typical: 16, at-most: 64}";

/// `at-most: 64` against a limit of 64.
#[test]
fn a_call_at_the_limit_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `at-most: 64` → `at-most: 100`.
#[test]
fn a_hundred_questions_against_a_limit_of_64_is_refused() {
    let out = check(edited(TREE, DECISION, AT_MOST, "questions: {typical: 16, at-most: 100}"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("at most 64"), "{}", out.stdout);
}

/// Mutation: the same, with `splits: {questions: 64}` under `route`.
#[test]
fn a_split_at_the_limit_makes_it_fit() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (DECISION, AT_MOST, "questions: {typical: 16, at-most: 100}"),
            (DECISION, "  api: decisions\n", "  api: decisions\n  splits: {questions: 64}\n"),
        ],
    )));
}

/// Mutation: the same, with `splits: {questions: 100}` — split into calls
/// that are still too big.
#[test]
fn a_split_above_the_limit_is_still_refused() {
    let out = check(edited_all(
        TREE,
        &[
            (DECISION, AT_MOST, "questions: {typical: 16, at-most: 100}"),
            (DECISION, "  api: decisions\n", "  api: decisions\n  splits: {questions: 100}\n"),
        ],
    ));
    assert_refused(&out, RULE);
}

/// Mutation: `{typical: 16, at-most: 64}` → `{typical: 100}`: with no
/// `at-most`, the typical value is what a call carries.
#[test]
fn a_typical_call_over_the_limit_is_refused_when_no_at_most_is_said() {
    let out = check(edited(TREE, DECISION, AT_MOST, "questions: {typical: 100}"));
    assert_refused(&out, RULE);
}

/// Mutation: `image-a`'s `images: {typical: 1}` → `{typical: 1, at-most: 2}`
/// against the picture engine's one picture per call.
#[test]
fn the_same_rule_holds_for_any_quantity() {
    let out = check(edited(
        TREE,
        "deployments/image-a/deployment.yaml",
        "images: {typical: 1}",
        "images: {typical: 1, at-most: 2}",
    ));
    assert_refused(&out, RULE);
}
