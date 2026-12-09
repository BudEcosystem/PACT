//! P25: what a typical call looks like — `typical-input:`, `typical-output:`
//! and `typical-at-once:` under `serving:` — so whatever serves the model can
//! be sized for it, held against the ceilings the agent already writes.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

const CATALOG: &str = "version: 1
models:
  small-local:
    served-by:
      - { runtime: vllm, endpoint: local }
    capabilities:
      context-window: { value: 8000, provenance: { source: the model card } }
    reasoning: { value: unknown, provenance: { source: nobody has placed it } }
  unplaced-local:
    served-by:
      - { runtime: vllm, endpoint: local }
    capabilities:
      context-window: { value: unknown, provenance: { source: not published } }
    reasoning: { value: unknown, provenance: { source: nobody has placed it } }
";

fn tree(agent: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-typical-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(dst.join("agents/desk")).unwrap();
    std::fs::create_dir_all(dst.join("models")).unwrap();
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: typical\ndescription: One agent, sized.\n",
    )
    .unwrap();
    std::fs::write(dst.join("models/catalog.yaml"), CATALOG).unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        format!("description: Answers.\ninstructions: Answer briefly.\n{agent}"),
    )
    .unwrap();
    dst
}

fn rules(agent: &str) -> Vec<(String, String)> {
    let dst = tree(agent);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dst);
    report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] != "note")
        .map(|d| {
            (
                d["rule"].as_str().unwrap().to_string(),
                d["severity"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn has(found: &[(String, String)], rule: &str) -> bool {
    found.iter().any(|(r, s)| r == rule && s == "warning")
}

#[test]
fn a_typical_call_within_every_ceiling_loads_clean() {
    let found = rules(
        "model: small-local\nsettings:\n  max-tokens: 1000\nserving:\n  runs-at-once-at-most: 20\n  \
         typical-input: 2k\n  typical-output: 300\n  typical-at-once: 10\n",
    );
    assert_eq!(found, Vec::<(String, String)>::new());
}

#[test]
fn usually_more_at_once_than_it_may_run_is_warned_about() {
    let found =
        rules("model: small-local\nserving:\n  runs-at-once-at-most: 4\n  typical-at-once: 10\n");
    assert!(
        has(&found, "loader/usually-more-at-once-than-it-may-run"),
        "{found:?}"
    );
}

#[test]
fn a_typical_answer_longer_than_max_tokens_is_warned_about() {
    let found = rules(
        "model: small-local\nsettings:\n  max-tokens: 200\nserving:\n  typical-output: 300\n",
    );
    assert!(
        has(&found, "loader/a-typical-answer-longer-than-it-may-be"),
        "{found:?}"
    );
}

#[test]
fn a_typical_call_bigger_than_the_models_window_is_warned_about() {
    let found = rules("model: small-local\nserving:\n  typical-input: 12k\n");
    assert!(
        has(&found, "loader/a-typical-call-bigger-than-the-model-holds"),
        "{found:?}"
    );
    let pinned = rules(
        "model:\n  - { id: small-local, alias: small-deployment }\nserving:\n  typical-input: 12k\n",
    );
    assert!(
        has(&pinned, "loader/a-typical-call-bigger-than-the-model-holds"),
        "{pinned:?}"
    );
}

#[test]
fn a_window_nobody_published_holds_no_typical_call_against_it() {
    let found = rules("model: unplaced-local\nserving:\n  typical-input: 12k\n");
    assert!(
        !has(&found, "loader/a-typical-call-bigger-than-the-model-holds"),
        "{found:?}"
    );
}

#[test]
fn a_typical_figure_is_a_size_or_a_count() {
    let found = rules("model: small-local\nserving:\n  typical-at-once: 0\n");
    assert!(found.iter().any(|(_, s)| s == "error"), "{found:?}");
}
