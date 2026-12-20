//! A `decided:` entry names a line the deployment writes, computes from lines
//! that exist, and is tuned by a change that writes it (docs/101 §4.10 and
//! rule 37, brought forward; docs/102 §4.4).
//!
//! The hole. `decided:` is keyed by where a value is written —
//! `pools.readers.unit.parallel.tp` — and since docs/102 §4.4 it is also the
//! one place a deployment narrows when a value may change. A key with one
//! letter wrong (`paralel`) decides nothing: the value the author meant goes
//! on being treated as set by hand, a planner never moves it, and the bind
//! time written beside it binds nothing. Before this file every such key
//! loaded clean, because `decided` is a map whose keys the schema cannot hold
//! to a path (`key-names:` reads one map's keys, not a path through several).
//!
//! `serving/a-decision-for-nothing` refuses:
//! - a key that is no place the deployment group declares (map keys — pool,
//!   work and kept names, the ways a unit is split, settings — are any name);
//! - a key nothing writes: not the merged deployment, and no `fill-in` of a
//!   package it uses (a fill-in left empty is the package rule's to report);
//! - an `inputs:` path that is no place the deployment group declares;
//! - a `by:` that names no change, or a change that writes another line.
//!
//! Measured before this file (stub `time::check`): every negative case below
//! loaded clean.
//!
//! Mutation, measured (2026-12-21): making `time::check` return at once fails
//! nine tests here, every `*_is_refused` test and the dotted-setting one.
//! Dropping the fill-in lookup (`a_fill_in_names` answering `false`) fails
//! `a_decision_on_a_line_a_package_leaves_to_be_filled_is_not_this_rules`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all, tree};

const RULE: &str = "serving/a-decision-for-nothing";
const PD: &str = "deployments/chat-pd/deployment.yaml";
const ONE: &str = "deployments/chat-one/deployment.yaml";

#[test]
fn the_decisions_of_the_minimal_catalogue_and_the_bind_fixture_check_clean() {
    assert_clean(&check(tree("serving-minimal")));
    assert_clean(&check(tree("serving-bind-time")));
    assert_eq!(check(tree("serving-tuned-package")).count(RULE), 0);
}

#[test]
fn a_key_that_names_no_place_is_refused() {
    let out = check(edited(
        "serving-minimal",
        PD,
        "pools.readers.unit.parallel.tp:",
        "pools.readers.unit.paralel.tp:",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'pools.readers.unit.paralel.tp'"), "{}", out.stdout);
    assert!(
        out.stdout.contains("parallel"),
        "the fix names the places there are: {}",
        out.stdout
    );
}

#[test]
fn a_key_under_a_field_that_holds_one_value_is_refused() {
    let out = check(edited(
        "serving-minimal",
        PD,
        "keeps.conversations.forgets.after:",
        "keeps.conversations.forgets.after.seconds:",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
}

#[test]
fn a_key_nothing_writes_is_refused() {
    // `tx` is a name a unit could be split by, so the place exists; this
    // deployment splits only by `tp`, so nothing is decided.
    let out = check(edited(
        "serving-minimal",
        PD,
        "pools.readers.unit.parallel.tp:",
        "pools.readers.unit.parallel.tx:",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("nothing in it writes"), "{}", out.stdout);
}

#[test]
fn a_key_naming_a_pool_the_deployment_lacks_is_refused() {
    let out = check(edited(
        "serving-minimal",
        PD,
        "pools.readers.unit.parallel.tp:",
        "pools.drafters.unit.parallel.tp:",
    ));
    assert_refused(&out, RULE);
}

#[test]
fn an_input_that_names_no_place_is_refused() {
    let out = check(edited("serving-minimal", PD, "[expects.turns.gap]", "[expects.turns.gaps]"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'expects.turns.gaps'"), "{}", out.stdout);
}

#[test]
fn by_naming_no_change_is_refused() {
    let out = check(edited("serving-bind-time", ONE, "    by: resize-batch\n", "    by: grow-batch\n"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("no change under `changes:` does 'grow-batch'"), "{}", out.stdout);
}

#[test]
fn by_naming_a_change_that_writes_another_line_is_refused() {
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "    writes: pools.together.settings.requests.at-once\n",
        "    writes: pools.together.settings.queue.order\n",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("writes 'pools.together.settings.queue.order'"), "{}", out.stdout);
}

#[test]
fn by_naming_a_change_that_says_nothing_it_writes_is_refused() {
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "    writes: pools.together.settings.requests.at-once\n",
        "",
    ));
    assert_refused(&out, RULE);
}

#[test]
fn a_decision_on_a_setting_key_that_holds_dots_is_found() {
    // `memory.device-fraction` is one setting; the path's last two segments
    // are one key, and the decision on it is not refused.
    let out = check(tree("serving-bind-time"));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "  pools.together.settings.memory.device-fraction:\n",
        "  pools.together.settings.memory.device-fraction-at-most:\n",
    ));
    assert_refused(&out, RULE);
}

#[test]
fn a_decision_on_a_line_a_package_leaves_to_be_filled_is_not_this_rules() {
    // The package leaves `requests.at-once` to the deployment; with the line
    // left out, the package's own rule says it is unfilled, and this rule
    // says nothing: one mistake, one message.
    let out = check(edited_all(
        "serving-tuned-package",
        &[(ONE, "    settings:\n      requests.at-once: \"64\"\n", "")],
    ));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
}

#[test]
fn a_decision_on_a_line_the_package_writes_is_found() {
    // `queue.order` is written by the package's shape, not by the deployment.
    let out = check(edited(
        "serving-tuned-package",
        ONE,
        "decided:\n",
        "decided:\n  pools.together.settings.queue.order:\n    how: pinned\n    source: the package\n",
    ));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
}

#[test]
fn a_unit_may_change_live_line_is_refused_as_an_unknown_field() {
    // docs/102 §4.4: `bound-at` replaces docs/101's `unit.may-change-live`.
    // The field is not declared, so strict decoding refuses it; the bind time
    // has one writer, `decided.<path>.bound-at`.
    let out = check(edited(
        "serving-minimal",
        PD,
        "unit: {devices-per-pod: 2, parallel: {tp: 2}}",
        "unit: {devices-per-pod: 2, parallel: {tp: 2}, may-change-live: yes}",
    ));
    assert_refused(&out, "schema/unknown-field");
    assert_eq!(out.told.len(), 1, "one mistake, one message: {}", out.stdout);
}
