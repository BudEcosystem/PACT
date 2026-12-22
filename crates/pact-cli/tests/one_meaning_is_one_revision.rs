//! A revision is what a deployment means, not how it is written or whether it
//! is locked: one meaning spelled another way compiles to the same fields, so
//! no change is planned between the two, and a lock moves no digest.

mod serving_support;
use serving_support::*;

const A: &str = "deployments/chat-a/deployment.yaml";
const PP2: &str = "deployments/chat-pp2/deployment.yaml";

fn compiled(root: &str, deployment: &str) -> Run {
    let r = run_in(None, &["compile", &format!("{root}/deployments/{deployment}")]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    r
}

/// The compile output with what a line's position alone moves taken out.
fn meaning(v: &serde_json::Value) -> serde_json::Value {
    let mut fields = v["fields"].as_array().unwrap().clone();
    for f in &mut fields {
        let f = f.as_object_mut().unwrap();
        // Who wrote it, and where.
        for k in ["at", "provenance", "origin"] {
            f.remove(k);
        }
    }
    serde_json::json!({"fields": fields, "pools": v["pools"]})
}

fn same(deployment: &str, edits: &[(&str, &str, &str)]) {
    let plain = compiled(&example().to_string_lossy(), deployment).json();
    let other = compiled(&edited_example(edits), deployment).json();
    assert_eq!(meaning(&plain)["fields"], meaning(&other)["fields"], "{edits:?}");
}

/// What is only compared as one spelling (the order of `runs:`, `"128"`) is
/// held by `what_runs_is_what_a_plan_changes.rs`.
///
/// Mutations, measured: `in_key_order` handing its value back as written
/// fails the first two; not dropping the checkpoint's own format fails the
/// third.
#[test]
fn another_spelling_of_one_meaning_is_the_same_deployment() {
    // The keys of a map inside a list.
    same("chat-a", &[(A, "      in: {text-tokens: {typical: 600, at-most: 4000}}", "      in: {text-tokens: {at-most: 4000, typical: 600}}")]);
    assert_eq!(
        compiled(&example().to_string_lossy(), "chat-a").stdout,
        compiled(&edited_example(&[(A, "      in: {text-tokens: {typical: 600, at-most: 4000}}", "      in: {text-tokens: {at-most: 4000, typical: 600}}")]), "chat-a").stdout,
        "to the byte, its digest with it"
    );
    // The number format the checkpoint is stored in, written out.
    let row = std::fs::read_to_string(example().join("catalog.yaml")).unwrap();
    let own = row[row.find("chat-model-a:").unwrap()..]
        .lines()
        .find_map(|l| l.trim().strip_prefix("checkpoint-precision:").map(|v| v.trim().to_string()))
        .expect("the row says its checkpoint's format");
    same("chat-a", &[(A, "    runs-on: {devices: [{class: gpu-80g}]}\n", &format!("    runs-on: {{devices: [{{class: gpu-80g}}]}}\n    precision: {{weights: {own}}}\n"))]);
}

/// A pool that says nothing of `can-run` runs what `runs` says and no more:
/// said, it is the same deployment.
#[test]
fn what_a_sibling_says_already_is_not_another_revision() {
    same("chat-pp2", &[(PP2, "    can-run: [read-prompt, write-answer]\n", "")]);
}

/// Locking pins what a revision reads; it is the same revision after.
///
/// Mutation, measured: counting `lock:` among what the digest covers fails
/// every line.
#[test]
fn a_lock_moves_no_identity() {
    let root = edited_example(&[]);
    let dep = format!("{root}/deployments/chat-a");
    let ir = |dep: &str| run_in(None, &["ir", dep, "--json"]).json();
    let (before, ir_before) = (compiled(&root, "chat-a").json(), ir(&dep));
    let r = run_in(None, &["check", "--lock", &dep]);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    let (after, ir_after) = (compiled(&root, "chat-a").json(), ir(&dep));
    assert_eq!(after["revision"]["locked"], true);
    assert_eq!(before["digest"], after["digest"]);
    assert_eq!(before["revision"]["spec"], after["revision"]["spec"]);
    let spec = |v: &serde_json::Value| v.pointer("/key/spec").or_else(|| v.pointer("/spec")).cloned();
    assert_eq!(spec(&ir_before), spec(&ir_after));
    // What was measured at it is still measured at it.
    let published = run_in(None, &["publish", &dep, "--json"]);
    assert!(published.stdout.contains("first-words-within") && !published.stdout.contains("nobody measured it"), "{}", published.stdout);
}

/// The YAML `text` with every map's keys the other way round (written as
/// JSON, which YAML reads).
fn turned(text: &str) -> String {
    use serde_json::Value;
    fn turn(v: Value) -> Value {
        match v {
            Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, turn(v))).collect::<Vec<_>>().into_iter().rev().collect()),
            Value::Array(a) => Value::Array(a.into_iter().map(turn).collect()),
            other => other,
        }
    }
    let node = pact_doc::parse_yaml(text, "record.yaml".into()).unwrap();
    turn(node.to_json()).to_string()
}

/// A record's keys in another order choose nothing else: the same hand-off
/// protocol, the same memory terms, the same walk.
///
/// Mutation, measured: taking the first protocol listed rather than the
/// least by name fails this.
#[test]
fn a_record_written_in_another_order_decides_the_same() {
    let root = edited_example(&[]);
    let plain: Vec<_> = ["chat-b-pd", "moe-pd"].iter().map(|d| compiled(&root, d).json()).collect();
    let walked = |root: &str| run_in(None, &["walk", &format!("{root}/deployments/chat-b-pd"), "--json"]).stdout;
    let before = walked(&root);
    let ir = |root: &str| {
        let into = fresh("ir");
        let r = run_in(None, &["ir", &format!("{root}/deployments/chat-b-pd"), "--into", &into.to_string_lossy()]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        let mut files: Vec<_> = std::fs::read_dir(into).unwrap().flatten().map(|e| e.file_name()).collect();
        files.sort();
        files
    };
    let kept = ir(&root);
    for folder in ["engines", "clusters/site-a", "deployments/chat-b-pd"] {
        for e in std::fs::read_dir(std::path::Path::new(&root).join(folder)).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "yaml") {
                let text = std::fs::read_to_string(e.path()).unwrap();
                std::fs::write(e.path(), turned(&text)).unwrap();
            }
        }
    }
    for (d, was) in ["chat-b-pd", "moe-pd"].iter().zip(&plain) {
        assert_eq!(meaning(was), meaning(&compiled(&root, d).json()), "{d}");
    }
    assert_eq!(before, walked(&root));
    assert_eq!(kept, ir(&root), "the artefact is filed under the same key");
}
