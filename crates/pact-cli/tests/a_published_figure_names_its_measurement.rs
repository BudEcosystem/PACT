//! **A published figure names its measurement** (docs/101 §5.2, acceptance
//! 15, the static half; docs/26 §6a).
//!
//! A deployment that has served publishes what was measured into the host's
//! `measurements/<deployment>.yaml`. A figure there is what a resolver will
//! read as a fact, so it says how it was measured: the harness, and how many
//! requests (`provenance.harness`, `provenance.sample-size`). A figure with
//! neither cannot be told from a planner's prediction:
//! `serving/a-published-figure-with-no-measurement`. A record that publishes
//! nothing — every figure left out, which is what `unknown` is here, since the
//! figures are numbers — needs no measurement. `prefix-reuse: none` claims
//! nothing either: it is what every reader assumes of a deployment nobody has
//! measured. A record named after no deployment is `key-names: deployments`.
//!
//! The hole, measured before: `rows::check` was empty, and
//! `measurements/chat-one.yaml` with `sample-size:` deleted loaded clean.
//!
//! Mutation, measured: make `rows::measurements` return at its first line and
//! the three `…_is_refused` tests fail (each check passes). Make `publishes`
//! answer `true` for `none` and `the_tree_checks_clean` fails on chat-pd's
//! record (three more fail with it, on the extra refusal). Deleting
//! `key-names: deployments` from `catalog.measurements` would leave
//! `a_record_named_after_no_deployment_is_refused_by_name` with nothing to
//! say; that attribute is the schema's and the mutation was not run here.

mod serving_support;

use serving_support::{
    assert_clean, assert_refused, check_with, copy_tree, edited, edited_all, fresh, tree,
};

const TREE: &str = "serving-rows";
const UNMEASURED: &str = "serving/a-published-figure-with-no-measurement";

fn refused_once(path: &str) -> String {
    let said = check_with(&[], path);
    assert_refused(&said, UNMEASURED);
    assert_eq!(said.count(UNMEASURED), 1, "{}", said.stdout);
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
    said.stdout
}

#[test]
fn the_tree_checks_clean() {
    // chat-one publishes with harness and sample size; chat-pd publishes
    // nothing yet.
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_figure_with_a_harness_and_no_sample_size_is_refused() {
    let path = edited(TREE, "measurements/chat-one.yaml", "  sample-size: 400\n", "");
    let said = refused_once(&path);
    assert!(said.contains("'sample-size'"), "{said}");
}

#[test]
fn a_figure_with_no_harness_is_refused() {
    let path = edited_all(
        TREE,
        &[
            ("measurements/chat-one.yaml", "  harness: a closed-loop run, four requests in flight, prompts drawn from the planned load\n", ""),
            ("measurements/chat-one.yaml", "  sample-size: 400\n", ""),
        ],
    );
    let said = refused_once(&path);
    assert!(said.contains("'input-seconds'") && said.contains("'harness'"), "{said}");
}

#[test]
fn a_measured_reuse_with_nothing_behind_it_is_refused() {
    let path = edited(
        TREE,
        "measurements/chat-pd.yaml",
        "prefix-reuse: none",
        "prefix-reuse: guaranteed",
    );
    refused_once(&path);
}

#[test]
fn a_record_that_publishes_nothing_needs_no_measurement() {
    let path = edited(TREE, "measurements/chat-pd.yaml", "prefix-reuse: none\n", "");
    assert_clean(&check_with(&[], &path));
}

#[test]
fn a_record_named_after_no_deployment_is_refused_by_name() {
    let path = fresh("misnamed-measurement");
    copy_tree(&tree(TREE), &path);
    let from = path.join("measurements/chat-pd.yaml");
    std::fs::rename(&from, from.with_file_name("chat-pdd.yaml")).unwrap();
    let said = check_with(&[], &path);
    assert_refused(&said, "schema/no-such-name");
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
}

/// The same refusal says the right things about a catalogue. A measurement is
/// a key of `measurements:`, so that section always "has" it; reported as the
/// name's real home, it made the refusal say "this workspace has that under
/// `measurements:`" in a host's catalogue, and warn off adding the deployment
/// the record is named after, which is one of the two fixes.
///
/// Mutation, measured: drop the `retain` in `pact-schema`'s `check_keys` and
/// this test fails on "this workspace has that under `measurements:`".
#[test]
fn a_record_named_after_no_deployment_is_told_to_rename_or_add_one() {
    let path = fresh("misnamed-measurement-wording");
    copy_tree(&tree(TREE), &path);
    let from = path.join("measurements/chat-pd.yaml");
    std::fs::rename(&from, from.with_file_name("chat-pdd.yaml")).unwrap();
    let said = check_with(&[], &path);
    assert_refused(&said, "schema/no-such-name");
    assert!(!said.stdout.contains("this workspace"), "{}", said.stdout);
    assert!(!said.stdout.contains("Do not add"), "{}", said.stdout);
    assert!(said.stdout.contains("chat-pd"), "{}", said.stdout);
    assert!(
        said.stdout.contains("`deployments/chat-pdd/deployment.yaml`"),
        "{}",
        said.stdout
    );
}

/// Each published figure reads as what it is: an input length to a figure
/// at or above nothing; a device class of the deployment's cluster to one.
///
/// Mutation, measured: make `rows::figures_read` return at once and this
/// test fails.
#[test]
fn a_figure_that_does_not_read_is_refused() {
    for (from, to) in [
        ("  \"1000\": 0.12\n", "  \"abc\": 0.12\n"),
        ("  \"1000\": 48\n", "  \"1000\": -48\n"),
        ("prefix-reuse: none\n", "prefix-reuse: none\nper-class: {ghost-class: 4}\n"),
    ] {
        let out = serving_support::check(serving_support::edited_example(&[("measurements/chat-a.yaml", from, to)]));
        serving_support::assert_refused(&out, "serving/a-published-figure-that-does-not-read");
    }
}
