//! Docs/101 §4.11e: a `record-basis: baseline` engine record — written for a
//! build nobody has characterised — decides no check. What it would have
//! refused arrives as a note under the same rule, and the check passes. And a
//! token whose `source:` is `unknown` (docs/102 §4.5) is reported, never relied
//! on: a decision resting on it is the warning
//! `serving/a-capability-nobody-sourced`, not an error.
//!
//! The hole: `decide_on` existed with nothing calling it, so a baseline record
//! either decided everything or nothing, and an unsourced token passed in
//! silence. Measured before these checks: every mutation here printed `OK`, with no note
//! and no warning.
//!
//! Mutation, measured: replacing `decide_on(basis, …)` in `refuse_unlisted`
//! with the plain error fails `a_baseline_record_reports_what_it_would_refuse`;
//! dropping the `Basis::Unsourced` branch of `Out::decide` fails
//! `a_refusal_resting_on_an_unsourced_token_is_reported_not_enforced`.

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";
const DEPLOYMENT: &str = "deployments/chat-split/deployment.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const CANNOT: &str = "serving/an-engine-that-cannot";
const UNSOURCED: &str = "serving/a-capability-nobody-sourced";

const BASELINE: (&str, &str, &str) = (ENGINE, "record-basis: exact", "record-basis: baseline");
const UNKNOWN_WORK: (&str, &str, &str) =
    (DEPLOYMENT, "kind: write-output", "kind: write-everything");

/// Mutation: `kind: write-everything` on an exact record — the control.
#[test]
fn an_exact_record_refuses() {
    let out = check(edited_all(TREE, &[UNKNOWN_WORK]));
    assert_refused(&out, CANNOT);
}

/// Mutations: `record-basis: baseline`, and `kind: write-everything`.
#[test]
fn a_baseline_record_reports_what_it_would_refuse() {
    let out = check(edited_all(TREE, &[BASELINE, UNKNOWN_WORK]));
    assert!(out.ok, "a baseline record refuses nothing:\n{}", out.stdout);
    assert_eq!(out.severity_of(CANNOT), Some("note"), "{}", out.stdout);
    assert_eq!(out.count(CANNOT), 1);
    assert!(
        out.stdout.contains("reported, not enforced"),
        "{}",
        out.stdout
    );
}

/// Mutations: `record-basis: baseline`, and the connector that refuses `pp`.
#[test]
fn a_baseline_records_combination_is_a_note_too() {
    let out = check(edited_all(
        TREE,
        &[
            BASELINE,
            (
                DEPLOYMENT,
                "protocol: kv/connector-a",
                "protocol: kv/connector-b",
            ),
        ],
    ));
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.severity_of(CANNOT), Some("note"), "{}", out.stdout);
}

/// Mutation: `record-basis: baseline` alone — nothing to report.
#[test]
fn a_baseline_record_that_would_refuse_nothing_says_nothing() {
    assert_clean(&check(edited_all(TREE, &[BASELINE])));
}

/// Mutation: the `pp` token's `source:` is `unknown`, and `readers` uses `pp`.
#[test]
fn a_pass_resting_on_an_unsourced_token_is_a_warning() {
    let changes = [(
        ENGINE,
        "source: the engine's manual, splitting a model into stages",
        "source: unknown",
    )];
    let out = check(edited_all(TREE, &changes));
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(
        out.severity_of(UNSOURCED),
        Some("warning"),
        "{}",
        out.stdout
    );
    assert_eq!(out.count(UNSOURCED), 1, "{}", out.stdout);
    let strict = check_with(&["--deny-warnings"], edited_all(TREE, &changes));
    assert!(!strict.ok, "a warning still fails --deny-warnings");
}

/// Mutations: connector B's `source:` is `unknown`, and the hand-off uses it
/// while `readers` splits by `pp` — the refusal is reported, not enforced.
#[test]
fn a_refusal_resting_on_an_unsourced_token_is_reported_not_enforced() {
    let out = check(edited_all(
        TREE,
        &[
            (
                ENGINE,
                "source: the engine's manual, connector B",
                "source: unknown",
            ),
            (
                DEPLOYMENT,
                "protocol: kv/connector-a",
                "protocol: kv/connector-b",
            ),
        ],
    ));
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.count(CANNOT), 0, "{}", out.stdout);
    assert!(out.count(UNSOURCED) >= 1, "{}", out.stdout);
    assert!(out.told.iter().all(|(s, _)| s != "error"), "{}", out.stdout);
}
