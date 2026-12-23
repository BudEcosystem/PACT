//! docs/102 §7.1 row L0 (plan §4.2): `pact ir` with a workspace holds every
//! L0 node as a reference `{workspace, path, digest}` — the dotted path into
//! the loaded workspace and the digest `pact demand` names — and no text of
//! the workspace: no instructions, no `says:`, no description, no tool body.
//! Each reference resolves back to the part of the workspace its node is.
//!
//! Fixtures: `tests/trees/serving-ir-agent` (the desk beside its catalogue)
//! and `examples/refund-desk` against `examples/serving`'s `chat-b-pd`.
//!
//! Owner: slice S2 of phases 5-6. Drives `pact ir` (slice S1's command):
//! passes after integration. Mutations measured on the builder underneath,
//! through `crates/pact-ir/tests/upper_a_workspace_is_referenced_and_never_copied.rs`
//! and `build::upper`'s unit tests: copying a stage's `says:` or an agent's
//! `instructions:` into an attribute fails "never copies"; a reference
//! written as a slashed file path fails "resolves"; a reference at another
//! digest than the loaded document's fails the digest.

mod serving_support;

use serving_support::{ir, repo, run_in};

const TREE: &str = "tests/trees/serving-ir-agent";

/// Every string of `v` of three words or more: prose a person wrote.
fn prose(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) if s.split_whitespace().count() > 2 => out.push(s.trim().to_string()),
        serde_json::Value::Array(a) => a.iter().for_each(|i| prose(i, out)),
        serde_json::Value::Object(m) => m.values().for_each(|i| prose(i, out)),
        _ => {}
    }
}

fn resolve<'a>(v: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    if path.is_empty() {
        return Some(v);
    }
    path.split('.').try_fold(v, |v, k| v.get(k))
}

/// The workspace as `pact show` prints it, and its digest as `pact demand`
/// names it.
fn loaded(workspace: &str) -> (serde_json::Value, String) {
    let shown = run_in(None, &["show", workspace]);
    let doc: serde_json::Value = serde_json::from_str(&shown.stdout).unwrap_or_else(|e| panic!("{e}: {}", shown.stderr));
    let digest = run_in(None, &["demand", workspace, "--json"]).json()["digest"].as_str().unwrap().to_string();
    (doc, digest)
}

fn holds_references_only(deployment: &str, workspace: &str, trace: &str, name: &str) {
    let run = ir(repo().join(deployment), &["--workspace", workspace, "--traces", trace, "--json"]);
    let out = run.json();
    let (doc, digest) = loaded(workspace);
    let l0: Vec<&serde_json::Value> = out["nodes"].as_array().unwrap().iter().filter(|n| n["level"] == "L0").collect();
    assert!(l0.len() > 3, "{}", run.stdout);
    for n in &l0 {
        let r = &n["provenance"]["reference"];
        assert_eq!(r["workspace"], name, "{n}");
        assert_eq!(r["digest"].as_str(), Some(digest.as_str()), "{}: the digest `pact demand` names", n["id"]);
        let path = r["path"].as_str().unwrap();
        assert!(resolve(&doc, path).is_some(), "{}: '{path}' resolves back into the workspace", n["id"]);
        assert_eq!(n["status"], "referenced");
    }
    let mut texts = Vec::new();
    prose(&doc, &mut texts);
    assert!(texts.len() > 5);
    for t in texts {
        assert!(!run.stdout.contains(&t), "the IR copies the workspace's text: {t:?}");
    }
}

#[test]
fn the_desk_is_referenced_and_never_copied() {
    holds_references_only(
        &format!("{TREE}/deployments/tries-a"),
        &format!("{TREE}/desk"),
        &format!("{TREE}/desk-run.json"),
        "desk",
    );
}

#[test]
fn the_refund_desk_is_referenced_and_never_copied() {
    holds_references_only(
        "examples/serving/deployments/chat-b-pd",
        "examples/refund-desk",
        "tests/trees/serving-demand/refund-desk-run.json",
        "refund-desk",
    );
}
