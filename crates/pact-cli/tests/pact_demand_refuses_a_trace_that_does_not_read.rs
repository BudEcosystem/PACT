//! A trace that does not decode is one diagnostic,
//! `cli/a-trace-that-does-not-read`, naming what is wrong, exit 1, nothing
//! on stdout (plan §2.1: strict decoding everywhere). So is a trace of
//! another workspace, under its own rule. A workspace that does not load
//! clean is refused before any trace is read.
//!
//! Mutation, measured: dropping `deny_unknown_fields` from `TraceStep` fails
//! `a_key_the_format_does_not_know`; refusing a missing file under another
//! rule fails `a_file_that_is_not_there`; passing the reader's YAML error on
//! under its own rule fails `a_trace_that_is_not_json_or_yaml`; skipping the
//! workspace-name check fails `a_trace_of_another_workspace`; reading a
//! workspace that has errors fails `a_workspace_that_does_not_load_clean`.

mod serving_support;

use serving_support::*;

fn demand_with(trace: &str) -> Run {
    let dir = fresh("demand-trace");
    let file = dir.join("t.json");
    std::fs::write(&file, trace).unwrap();
    run_in(None, &["demand", "examples/refund-desk", "--traces", file.to_str().unwrap(), "--json"])
}

fn refused_once(r: &Run, rule: &str) {
    assert_eq!(r.code, 1, "{}{}", r.stdout, r.stderr);
    assert!(r.stdout.is_empty(), "{}", r.stdout);
    assert_eq!(r.told.iter().filter(|(_, x)| x == rule).count(), 1, "{}", r.stderr);
    assert_eq!(r.told.len(), 1, "{}", r.stderr);
}

#[test]
fn a_key_the_format_does_not_know() {
    let r = demand_with(r#"{"trace-version": 1, "workspace": "refund-desk", "runs": [{"case": "c", "agent": "refund-desk", "steps": [{"step": 1, "prompt-tokens": 1, "completion-tokens": 1, "prompt-token": 2, "started-at-ms": 0, "ended-at-ms": 1}]}]}"#);
    refused_once(&r, "cli/a-trace-that-does-not-read");
    assert!(r.stderr.contains("prompt-token"), "the field is named: {}", r.stderr);
}

#[test]
fn a_file_that_is_not_there() {
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", "tests/trees/serving-demand/no-such-run.json"]);
    refused_once(&r, "cli/a-trace-that-does-not-read");
}

#[test]
fn a_trace_that_is_not_json_or_yaml() {
    refused_once(&demand_with("{ this is not a trace"), "cli/a-trace-that-does-not-read");
}

#[test]
fn a_trace_of_another_workspace() {
    let r = demand_with(r#"{"trace-version": 1, "workspace": "another-desk", "runs": []}"#);
    refused_once(&r, "demand/a-trace-of-another-workspace");
}

#[test]
fn a_workspace_that_does_not_load_clean() {
    let dir = fresh("demand-broken-desk");
    copy_tree(&repo().join("examples/refund-desk"), &dir);
    let limits = dir.join("agents/refund-desk/limits.yaml");
    let text = std::fs::read_to_string(&limits).unwrap();
    assert!(text.contains("steps-at-most: 12"));
    std::fs::write(&limits, text.replacen("steps-at-most: 12", "steps-at-most: twelve", 1)).unwrap();
    let r = run_in(None, &["demand", dir.to_str().unwrap(), "--traces", "tests/trees/serving-demand/refund-desk-run.json"]);
    assert_eq!(r.code, 1, "{}{}", r.stdout, r.stderr);
    assert!(r.stdout.is_empty());
    assert!(r.stderr.contains("`pact demand` reads a workspace that loads clean"), "{}", r.stderr);
}
