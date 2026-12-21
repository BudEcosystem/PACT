//! **One field, one writer** (docs/101 §8.1 rule 5, §12 test 8; docs/102
//! §8.7 rules 1 and 2): no field of a deployment is written while it serves
//! by two writers, refused as `serving/two-writers-for-one-field` where the
//! second writer is written.
//!
//! - A pool whose count `follows:` a signal is written by the controller's
//!   count lane; a change that writes that count is a second writer.
//! - A `tuned` decision is written by the tuner lane, through the change its
//!   `by:` names; any other change writing it is a second writer.
//! - Two changes that write one path are two writers.
//!
//! The fixture `tests/trees/serving-records` had exactly the first conflict
//! (`writers` follows `running-requests`, and `changes: [{does: scale,
//! writes: replicas.pools.writers}]`); its change now says what it does and
//! writes nothing, acting on the count the lane decides.
//!
//! Mutation (doc 101 test 8: "allow a scaler and a change both to write a
//! pool's count"), measured: drop the count-lane loop of
//! `serving/writers.rs::one` (the `follows` join) and
//! `a_change_that_writes_a_count_the_lane_writes_is_refused` and
//! `a_scale_change_under_a_following_pool_is_refused` fail (2 of 7); drop the
//! `decided:` loop and the two tuned tests fail; drop the last loop and
//! `two_changes_that_write_one_path_are_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all, tree};

const RULE: &str = "serving/two-writers-for-one-field";
const RECORDS: &str = "serving-records";
const SPLIT: &str = "deployments/chat-split/deployment.yaml";
const CHANGE: &str = "  - {does: scale, on: signal}";

#[test]
fn the_fixture_has_one_writer_per_field() {
    assert_clean(&check(tree(RECORDS)));
    assert_clean(&check(tree("serving-bind-time")));
    assert_clean(&check(tree("serving-tuned-package")));
}

#[test]
fn a_change_that_writes_a_count_the_lane_writes_is_refused() {
    let out = check(edited(RECORDS, SPLIT, CHANGE, "  - {does: scale, writes: replicas.pools.writers, on: signal}"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("`follows: running-requests`"), "{}", out.stdout);
    assert!(out.stdout.contains("take `writes: replicas.pools.writers` off"), "{}", out.stdout);
}

#[test]
fn a_scale_change_under_a_following_pool_is_refused() {
    let out = check(edited(RECORDS, SPLIT, CHANGE, "  - {does: scale, writes: replicas.pools.writers.at-most, on: signal}"));
    assert_refused(&out, RULE);
}

#[test]
fn a_change_that_writes_the_count_of_a_pool_that_follows_nothing_is_its_one_writer() {
    let out = check(edited_all(
        RECORDS,
        &[
            (SPLIT, CHANGE, "  - {does: scale, writes: replicas.pools.writers, on: signal}"),
            (SPLIT, "writers: {at-least: 1, at-most: 16, follows: running-requests}", "writers: {at-least: 1, at-most: 16}"),
        ],
    ));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
    assert!(out.ok, "{}", out.stdout);
}

const BIND: &str = "serving-bind-time";
const ONE: &str = "deployments/chat-one/deployment.yaml";
const BATCH_CHANGE: &str = "changes:\n  - does: resize-batch\n    writes: pools.together.settings.requests.at-once\n    on: signal\n";

#[test]
fn a_second_change_writing_a_tuned_value_is_refused() {
    let out = check(edited(
        BIND,
        ONE,
        BATCH_CHANGE,
        &format!("{BATCH_CHANGE}  - does: drain\n    writes: pools.together.settings.requests.at-once\n"),
    ));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("by the change 'resize-batch' its `by:` names"), "{}", out.stdout);
}

#[test]
fn a_tuned_value_with_no_by_is_the_tuner_lanes_alone() {
    let out = check(edited(BIND, ONE, "    by: resize-batch\n", ""));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("by the tuner lane"), "{}", out.stdout);
    assert!(out.stdout.contains("`by: resize-batch`"), "{}", out.stdout);
}

#[test]
fn two_changes_that_write_one_path_are_refused() {
    let out = check(edited(
        RECORDS,
        SPLIT,
        CHANGE,
        "  - {does: scale, writes: pools.writers.settings.kv.layout, on: signal}\n  - {does: drain, writes: pools.writers.settings.kv.layout}",
    ));
    assert!(out.stdout.contains("the changes 'scale' and 'drain' both write it"), "{}", out.stdout);
}
