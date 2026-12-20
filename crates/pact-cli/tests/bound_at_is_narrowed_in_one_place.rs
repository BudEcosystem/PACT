//! How late a value may change is said in one place, and a deployment may
//! only narrow it (docs/102 §4.4, `serving/bound-at-wider-than-the-engine`).
//!
//! The hole. A value bound at `start` changes only by starting the engine
//! again; one bound `live` may be changed while it serves. docs/101 wrote this
//! as `unit.may-change-live`, one flag on one group, and nothing held it to
//! the engine: a deployment could promise a live change of a setting the
//! engine reads once at start, and the first change while serving would do
//! nothing, or restart every member. docs/102 §4.4 makes `bound-at` single
//! source: the schema's default per field (`bound-at:` in
//! `spec/schema.yaml`; absent means `start`), intersected with the engine
//! record's word for a setting (`settings.<name>.bound-at`; absent means
//! `start`). A deployment narrows it in one place, `decided.<path>.bound-at`,
//! and never widens it.
//!
//! Measured before this file (stub `time::check`): every negative case below
//! loaded clean.
//!
//! Mutation, measured (2026-12-21): making `time::check` return at once fails
//! six tests here, every refusal and the baseline note. Holding a setting to
//! the schema's default alone (never reading the engine's token) fails six,
//! among them `every_narrowing_in_the_bind_fixture_checks_clean`, because a
//! setting the engine binds `live` is then refused. Refusing any bind time
//! other than the ceiling (`!=` for `>`) fails
//! `the_engine_can_widen_nothing_the_deployment_did_not_ask_for` and
//! `a_bind_time_later_than_live_is_refused_on_a_live_field`, whose second half
//! narrows a live default to `start`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all, repo, tree};

const RULE: &str = "serving/bound-at-wider-than-the-engine";
const ONE: &str = "deployments/chat-one/deployment.yaml";
const ENGINE: &str = "engines/token-engine.yaml";

#[test]
fn every_narrowing_in_the_bind_fixture_checks_clean() {
    // A live setting decided live, a start setting decided start, a live
    // field decided live, and a field with no default decided start.
    assert_clean(&check(tree("serving-bind-time")));
}

#[test]
fn a_setting_the_engine_binds_at_start_may_not_change_live() {
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "source: the site's memory sweep\n    bound-at: start",
        "source: the site's memory sweep\n    bound-at: live",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("bound at `start`"), "{}", out.stdout);
    assert!(out.stdout.contains("`bound-at: start`"), "the fix says what to write: {}", out.stdout);
}

#[test]
fn a_setting_the_engine_says_nothing_about_is_bound_at_start() {
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "    source: the engine's default\n",
        "    source: the engine's default\n    bound-at: live\n",
    ));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("which means `start`"), "{}", out.stdout);
}

#[test]
fn a_live_setting_may_not_change_per_request() {
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "within: [16, 128]\n    bound-at: live",
        "within: [16, 128]\n    bound-at: request",
    ));
    assert_refused(&out, RULE);
}

#[test]
fn the_engine_can_widen_nothing_the_deployment_did_not_ask_for() {
    // The engine allowing `live` does not make a decision that says `start`
    // wrong: narrower is always allowed.
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "within: [16, 128]\n    bound-at: live",
        "within: [16, 128]\n    bound-at: start",
    ));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
}

#[test]
fn a_field_with_no_default_is_bound_at_start() {
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "source: one device holds the model\n    bound-at: start",
        "source: one device holds the model\n    bound-at: live",
    ));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'unit.parallel'"), "{}", out.stdout);
}

#[test]
fn a_bind_time_later_than_live_is_refused_on_a_live_field() {
    // `replicas.pools.<pool>.at-most` is bound `live` by the schema.
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "source: the site's device budget\n    bound-at: live",
        "source: the site's device budget\n    bound-at: step",
    ));
    assert_refused(&out, RULE);
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "source: the site's device budget\n    bound-at: live",
        "source: the site's device budget\n    bound-at: start",
    ));
    assert_eq!(out.count(RULE), 0, "narrowing a live default is allowed: {}", out.stdout);
}

#[test]
fn a_baseline_record_reports_the_widening_and_refuses_nothing() {
    let out = check(edited_all(
        "serving-bind-time",
        &[
            (ENGINE, "record-basis: exact", "record-basis: baseline"),
            (
                ONE,
                "source: the site's memory sweep\n    bound-at: start",
                "source: the site's memory sweep\n    bound-at: live",
            ),
        ],
    ));
    assert_eq!(out.severity_of(RULE), Some("note"), "{}", out.stdout);
}

#[test]
fn a_bind_time_written_anywhere_but_decided_is_refused() {
    // One writer: a `bound-at:` on a pool is no field of a pool.
    let out = check(edited(
        "serving-bind-time",
        ONE,
        "    engine: token-engine\n",
        "    engine: token-engine\n    bound-at: live\n",
    ));
    assert_refused(&out, "schema/unknown-field");
    assert_eq!(out.count(RULE), 0);
}

#[test]
fn the_specification_writes_a_bind_time_as_a_value_in_two_places_only() {
    // `bound-at` is a field a deployment or a record writes in exactly two
    // groups: a decision (`decided.<path>.bound-at`) and an engine's setting
    // token. Every other `bound-at:` in the specification is the schema's
    // own default on a field, which is the other half of the one source.
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut group = String::new();
    let mut declared = Vec::new();
    for line in text.lines() {
        if line.len() > 2 && line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':') {
            group = line.trim().trim_end_matches(':').to_string();
        }
        if line.starts_with("      bound-at:") {
            declared.push(group.clone());
        }
    }
    assert_eq!(declared, ["decision", "setting-token"], "{declared:?}");
    let defaults = text.lines().filter(|l| l.starts_with("        bound-at: ")).count();
    assert!(defaults >= 5, "the schema gives {defaults} fields a bind time of their own");
}
