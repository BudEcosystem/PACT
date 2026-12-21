//! `pact plan-change --json` prints one JSON document, byte-identical for the
//! same target revision and the same observed state; without `--json`, a
//! short report naming the classes, the gate, the kind and the DAG.
//!
//! The document is `{deployment, target, generation, observed, diff, plan}`:
//! the target revision by its three names, the generation it is rendered at
//! (the observed one + 1), what was observed (its tick, generation and the
//! running revisions), the diff and the plan, each in the order their own
//! `to_json` writes.
//!
//! Mutation, measured: writing the process id into the document fails
//! `the_json_document_is_byte_identical_and_whole` (two runs differ);
//! rendering at the observed generation rather than one above it fails it at
//! `generation`.

mod pact_plan_change_live;
mod serving_support;

use pact_plan_change_live::*;
use serving_support::*;

#[test]
fn the_json_document_is_byte_identical_and_whole() {
    let sc = scene();
    let o = sc.observed("full.json", 8, 0);
    let args = ["plan-change", &sc.dep(), "--observed", &o, "--target", "lws", "--target", "llm-d", "--json"];
    let a = run_in(None, &args);
    let b = run_in(None, &args);
    assert!(a.code == 0 || a.code == 1, "{}", a.stderr);
    assert_eq!(a.stdout, b.stdout);
    assert_eq!(a.code, b.code);
    let doc: serde_json::Value = serde_json::from_str(&a.stdout).unwrap();
    for key in ["deployment", "target", "generation", "observed", "diff", "plan"] {
        assert!(doc.get(key).is_some(), "{key} in {doc:#}");
    }
    assert_eq!(doc["deployment"], "chat-live");
    assert_eq!(doc["generation"], 2, "rendered one above generation 1");
    assert_eq!(doc["observed"]["running"], serde_json::json!([sc.r12_short]));
    assert_eq!(doc["plan"]["target"], doc["target"]);
    assert!(doc["plan"]["status"]["status"].as_str().is_some());
}

#[test]
fn the_report_names_the_classes_the_gate_and_the_plan() {
    let sc = scene();
    let o = sc.observed("full.json", 8, 0);
    let r = run_in(None, &["plan-change", &sc.dep(), "--observed", &o, "--target", "lws"]);
    assert!(r.code == 0 || r.code == 1, "{}", r.stderr);
    for line in ["plan-change chat-live: ", "classes: ", "changes: ", "drift: ", "gate: need ", "plan: "] {
        assert!(r.stdout.contains(line), "{line} in\n{}", r.stdout);
    }
    assert!(r.stdout.contains(&format!("{} → ", sc.r12_short)), "{}", r.stdout);
}
