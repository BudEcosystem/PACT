//! **A layout multiplies to its devices** (docs/101 §8.1 rule 10, acceptance
//! 5, Rust half; docs/102 §4.5, §5.4).
//!
//! A pool's `unit.parallel` says how the work is split across one member's
//! devices; `pods × devices-per-pod` says how many devices that member has.
//! The two have to agree, under the relations the ENGINE's record gives its
//! axes (`parallel-axes.<axis>.occupies`): an axis that `multiplies` takes
//! devices of its own, one `within` another splits that axis's groups on the
//! same devices, and one on the `same-ranks-as` another uses that axis's
//! devices — so `dp: 32, ep: 32` is 32 devices, not 1024. The checker knows no
//! axis by name; every reading it makes is a row of `spec/serving-fit.yaml`
//! `layouts:`, which a unit test in `serving/fit.rs` holds the code to (the
//! Python port reads the same rows in a later phase).
//!
//! The hole, measured before: the rule did not exist, so `tp: 4` on a unit of
//! two devices checked clean, and nothing said how a relation between axes
//! counts.
//!
//! Mutation, measured: making every axis multiply (ignoring the record's
//! `occupies:`) fails `the_pp_two_example_and_its_neighbours_check_clean` —
//! the clean `wide` deployment is refused at 1024 devices — and
//! `four_ways_on_two_devices_is_refused_with_the_count_and_the_fix`, which
//! then counts that second refusal too. The Python half of acceptance 5
//! (the same rows read by the second port) lands with the adapters phase.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, repo, tree};

const TREE: &str = "serving-layouts";
const RULE: &str = "serving/a-layout-that-does-not-fill-its-unit";

#[test]
fn the_pp_two_example_and_its_neighbours_check_clean() {
    // tp 4 × pp 2 over two machines of four devices, kept together at a rack;
    // dp 32 with ep 32 on 32 devices; tp 2 on two; tp 1 on one.
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn four_ways_on_two_devices_is_refused_with_the_count_and_the_fix() {
    let said = check(edited(
        TREE,
        "deployments/split/deployment.yaml",
        "parallel: {tp: 2}}",
        "parallel: {tp: 4}}",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout
            .contains("'parallel' multiplies to 4, and this unit has 2 devices."),
        "{}",
        said.stdout
    );
    assert!(said.stdout.contains("write `tp: 2`"), "{}", said.stdout);
}

#[test]
fn a_second_stage_is_counted_across_the_machines() {
    let said = check(edited(
        TREE,
        "deployments/pp-two/deployment.yaml",
        "parallel: {tp: 4, pp: 2}",
        "parallel: {tp: 4, pp: 4}",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("'parallel' multiplies to 16, and this unit has 2 × 4 = 8 devices."),
        "{}",
        said.stdout
    );
}

#[test]
fn experts_on_the_data_parallel_ranks_take_no_devices_of_their_own() {
    // The same deployment, against a record that says `ep` multiplies: now
    // the layout comes to 1024 devices on a unit of 32.
    let said = check(edited(
        TREE,
        "engines/token-engine.yaml",
        "occupies: same-ranks-as",
        "occupies: multiplies",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout
            .contains("'parallel' multiplies to 1024, and this unit has 8 × 4 = 32 devices."),
        "{}",
        said.stdout
    );
}

#[test]
fn nesting_names_only_the_axes_the_layout_splits_by() {
    let said = check(edited(
        TREE,
        "deployments/pp-two/deployment.yaml",
        "nesting: [pp, tp]",
        "nesting: [pp, tp, ep]",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("'nesting' names 'ep'"),
        "{}",
        said.stdout
    );
}

#[test]
fn the_refusal_is_the_sentence_the_shared_table_prints() {
    // The first row of `layouts:` is docs/101 §8.1's example; the checker
    // prints its `says:` word for word.
    let table = std::fs::read_to_string(repo().join("spec/serving-fit.yaml")).unwrap();
    let says = "'parallel' multiplies to 4, and this unit has 2 devices.";
    assert!(
        table.contains(&format!("says: \"{says}\"")),
        "spec/serving-fit.yaml no longer holds the row this test prints"
    );
    let said = check(edited(
        TREE,
        "deployments/split/deployment.yaml",
        "parallel: {tp: 2}}",
        "parallel: {tp: 4}}",
    ));
    assert!(said.stdout.contains(says), "{}", said.stdout);
}

// A unit too large to count. Two ten-digit factors, each a count the schema
// reads, multiply past what a 64-bit count holds: the check panicked on the
// overflow in a debug build and wrapped in a release one, and a layout that
// saturated to the same value as its unit read as equal. Now a product past
// the schema's largest count is refused as one, under the same rule.
//
// Mutation, measured: drop the `COUNTABLE` guard in `fit.rs::layout_of_pool`
// and `a_unit_too_large_to_count_is_refused_not_a_panic` fails on the exit
// code (101, a panic, before `saturating_mul` at the replica count).

#[test]
fn a_unit_too_large_to_count_is_refused_not_a_panic() {
    for (unit, parallel) in [
        ("devices-per-pod: 5000000000, pods: 5000000000", "tp: 1"),
        ("devices-per-pod: 5000000000, pods: 5000000000", "tp: 5000000000, pp: 5000000000"),
    ] {
        let copy = serving_support::edited_example(&[(
            "deployments/chat-a/deployment.yaml",
            "unit: {devices-per-pod: 1, parallel: {tp: 1}}",
            &format!("unit: {{{unit}, parallel: {{{parallel}}}}}"),
        )]);
        let out = check(&copy);
        assert_refused(&out, RULE);
        assert!(out.stdout.contains("more devices than can be counted"), "{}", out.stdout);
        assert!(!out.stdout.contains("18446744073709551615"), "{}", out.stdout);
    }
}
