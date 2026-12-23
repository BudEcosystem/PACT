//! **Replica bounds hold together over whole numbers** (docs/101 §4.7, §8.1
//! rule 7; acceptance 6).
//!
//! `replicas:` bounds each pool's count (`at-least`, `at-most`), keeps two
//! pools in proportion (`ratio`) and caps the devices of the whole deployment
//! (`devices-at-most`). Each bound can hold alone while together they cannot:
//! one reader for every one to four writers, readers stopping at one and
//! writers starting at eight. The checker narrows every count to the least
//! fixed point of all the bounds over whole numbers, and refuses a system
//! with no solution under `serving/replicas-that-cannot-all-hold`, naming the
//! bounds that meet. The solver is held to the rows of
//! `spec/serving-fit.yaml` `replicas:` by a unit test in `serving/fit.rs`.
//!
//! The hole, measured before: nothing read `replicas:` beyond its types, so
//! the contradiction below checked clean.
//!
//! Mutation, measured: checking each pool's bounds alone (the solver's ratio
//! step skipped) fails
//! `bounds_that_hold_alone_and_not_together_are_refused_by_name`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, tree};

const TREE: &str = "serving-layouts";
const FILE: &str = "deployments/split/deployment.yaml";
const RULE: &str = "serving/replicas-that-cannot-all-hold";

#[test]
fn bounds_that_meet_check_clean() {
    // readers 1..1, writers 1..16, readers / writers within 0.25..2: writers
    // narrow to 1..4, which is fine.
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn bounds_that_hold_alone_and_not_together_are_refused_by_name() {
    let said = check(edited(
        TREE,
        FILE,
        "writers: {at-least: 1, at-most: 16",
        "writers: {at-least: 8, at-most: 16",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    for bound in [
        "'writers' runs at least 8",
        "'readers' runs at most 1",
        "'readers' is at least 0.25 × 'writers'",
    ] {
        assert!(
            said.stdout.contains(bound),
            "missing {bound:?}:\n{}",
            said.stdout
        );
    }
    assert!(
        !said.stdout.contains("the deployment uses at most"),
        "the device ceiling is not one of them:\n{}",
        said.stdout
    );
}

#[test]
fn the_fewest_members_must_fit_the_device_ceiling() {
    // One reader of two devices and one writer of one is three devices.
    let said = check(edited(
        TREE,
        FILE,
        "devices-at-most: 32",
        "devices-at-most: 2",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("the deployment uses at most 2 devices"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_bound_for_a_pool_the_deployment_lacks_is_a_name_for_nothing() {
    let said = check(edited(
        TREE,
        FILE,
        "    writers: {at-least: 1",
        "    writer: {at-least: 1",
    ));
    assert_refused(&said, "serving/a-name-for-nothing");
    assert_eq!(
        said.count(RULE),
        0,
        "one mistake, one message:\n{}",
        said.stdout
    );
}

#[test]
fn a_ratio_end_that_names_no_pool_is_a_name_for_nothing() {
    let said = check(edited(
        TREE,
        FILE,
        "to: writers, at-least",
        "to: writer, at-least",
    ));
    assert_refused(&said, "serving/a-name-for-nothing");
    assert_eq!(said.count(RULE), 0, "{}", said.stdout);
}

/// Consistent bounds as large as the schema reads are not a system that
/// grows without end. The solver's sentinel used to be 2^40, so fifteen
/// nines read as "cannot all hold" with no bound in conflict.
///
/// Mutation, measured: put `ENDLESS` back at `1 << 40` in `serving/fit.rs`
/// and this test fails.
#[test]
fn the_largest_bounds_the_schema_reads_are_held_as_written() {
    let copy = serving_support::edited_example(&[(
        "deployments/chat-a/deployment.yaml",
        "together: {at-least: 1, at-most: 4, follows: queue-depth}",
        "together: {at-least: 999999999999999, at-most: 999999999999999, follows: queue-depth}",
    )]);
    let said = check(&copy);
    assert_eq!(said.count(RULE), 0, "{}", said.stdout);
}
