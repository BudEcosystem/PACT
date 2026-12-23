//! **A unit across nodes is kept together** (docs/101 §4.3, §4.11c; the pp-2
//! example).
//!
//! A unit of `pods: 2` is one member over two machines whose devices wait
//! for each other every step. Something has to keep those machines together:
//! `runs-on.keep-together` at a level of the cluster that holds more than one
//! machine — a level that contains `node` through `contains:`. Without one,
//! or at `node` itself, the unit is
//! `serving/a-unit-across-nodes-with-nothing-keeping-it-together`; a level
//! the cluster does not have is `serving/a-name-for-nothing`; and a member
//! that puts more devices on one machine than a machine of its class has is
//! `serving/a-device-asked-for-that-no-class-has`.
//!
//! The hole, measured before: a two-machine unit with nothing keeping it
//! together checked clean.
//!
//! Mutation, measured: reading `contains:` one step deep only (a level holds
//! machines only when it names `node` itself) fails
//! `a_level_that_holds_machines_through_another_is_enough`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, edited_all, tree};

const TREE: &str = "serving-layouts";
const FILE: &str = "deployments/pp-two/deployment.yaml";
const RULE: &str = "serving/a-unit-across-nodes-with-nothing-keeping-it-together";

#[test]
fn the_pp_two_example_kept_together_at_a_rack_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn two_machines_with_nothing_keeping_them_together_are_refused() {
    let said = check(edited(
        TREE,
        FILE,
        "      keep-together: {level: rack, mode: pack}\n",
        "",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(said.stdout.contains("spans 2 machines"), "{}", said.stdout);
    assert!(
        said.stdout.contains("keep-together: {level: rack"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_level_of_one_machine_does_not_hold_two() {
    let said = check(edited(
        TREE,
        FILE,
        "{level: rack, mode: pack}",
        "{level: node, mode: pack}",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("'node' is one machine"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_level_the_cluster_does_not_have_is_a_name_for_nothing() {
    let said = check(edited(
        TREE,
        FILE,
        "{level: rack, mode: pack}",
        "{level: row, mode: pack}",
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
fn a_level_that_holds_machines_through_another_is_enough() {
    let said = check(edited_all(
        TREE,
        &[
            (
                "clusters/site-b/cluster.yaml",
                "  rack: {contains: [node]}\n",
                "  rack: {contains: [node]}\n  row: {contains: [rack]}\n",
            ),
            (
                FILE,
                "{level: rack, mode: pack}",
                "{level: row, mode: pack}",
            ),
        ],
    ));
    assert_clean(&said);
}

#[test]
fn more_devices_on_a_machine_than_it_has_are_refused() {
    let said = check(edited(
        TREE,
        "clusters/site-b/cluster.yaml",
        "per-node: 4",
        "per-node: 2",
    ));
    assert_refused(&said, "serving/a-device-asked-for-that-no-class-has");
    assert!(
        said.stdout.contains(
            "Pool 'stages' puts 4 devices on each machine, and a 'gpu-40g' machine has 2."
        ),
        "{}",
        said.stdout
    );
}

const CLUSTER: &str = "clusters/site-b/cluster.yaml";

/// A level that contains itself, directly or through another, has no size:
/// `serving/a-level-that-contains-itself`, at the cluster's own line.
///
/// Mutation, measured: make `records.rs::check_levels` return at once and
/// this test fails.
#[test]
fn a_level_that_contains_itself_is_refused_at_the_cluster() {
    for (from, to) in [
        ("  rack: {contains: [node]}", "  rack: {contains: [rack]}"),
        ("  node: {contains: []}\n  rack: {contains: [node]}", "  node: {contains: [rack]}\n  rack: {contains: [node]}"),
    ] {
        let out = check(edited(TREE, CLUSTER, from, to));
        assert_refused(&out, "serving/a-level-that-contains-itself");
        assert!(out.stdout.contains("clusters/site-b/cluster.yaml:"), "{}", out.stdout);
    }
}

/// With no level that contains machines, the fix suggests none: it says to
/// add one, or to keep each member on one machine.
///
/// Mutation, measured: suggest `rack` whatever the cluster has (the old
/// `map_or("rack", …)`) and this test fails.
#[test]
fn with_no_level_holding_machines_no_level_is_suggested() {
    let out = check(edited(TREE, CLUSTER, "  rack: {contains: [node]}", "  rack: {contains: []}"));
    assert_refused(&out, RULE);
    assert!(!out.stdout.contains("`level: rack`"), "{}", out.stdout);
    assert!(out.stdout.contains("give the cluster a level that contains 'node'"), "{}", out.stdout);
}
