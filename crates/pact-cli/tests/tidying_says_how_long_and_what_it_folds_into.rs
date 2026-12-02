//! P24: a context policy says how long a conversation may get as a length the
//! same on every model (`when-longer-than:`), a step may keep the passages that
//! bear on the latest messages word for word (`quote-older`), and a
//! `summarise-older` step says what its summaries fold into (`folds-into:`) —
//! which no other move writes.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A workspace whose agent `desk` tidies by `context-policies/long.yaml`,
/// written as `policy`.
fn tree(policy: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-tidying-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    for dir in ["agents/desk", "context-policies"] {
        std::fs::create_dir_all(dst.join(dir)).unwrap();
    }
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: t\ndescription: Tidies.\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        "description: Answers.\ninstructions: Answer briefly.\ncontext-policy: long\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("context-policies/long.yaml"),
        format!("description: Keeps it short.\nsummarised-by: qwen2.5-14b-instruct\n{policy}"),
    )
    .unwrap();
    dst
}

fn rules(policy: &str) -> (i32, Vec<String>) {
    let dst = tree(policy);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dst);
    (
        out.status.code().unwrap_or(-1),
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["severity"] != "note")
            .map(|d| d["rule"].as_str().unwrap().to_string())
            .collect(),
    )
}

const TIDIES: &str = "when-full: 90%\nwhen-longer-than: 24k\nthen:\n  - what: quote-older\n  \
     - what: summarise-older\n    folds-into: a-summary-each-time\n  - what: keep-recent-only\n    \
     down-to: the last 10 messages\n";

#[test]
fn a_policy_that_tidies_at_a_length_quotes_and_folds_loads_and_is_carried() {
    assert_eq!(rules(TIDIES), (0, vec![]));
    let dst = tree(TIDIES);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["show", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let policy = &doc["context-policies"]["long"];
    assert_eq!(policy["when-longer-than"], "24k");
    assert_eq!(policy["then"][0]["what"], "quote-older");
    assert_eq!(policy["then"][1]["folds-into"], "a-summary-each-time");
    let _ = std::fs::remove_dir_all(&dst);
    assert_eq!(
        rules(
            "when-longer-than: 24k\nthen:\n  - what: summarise-older\n    folds-into: one-summary\n"
        ),
        (0, vec![]),
        "a length alone, and the default fold written out"
    );
}

#[test]
fn a_fold_on_a_step_that_folds_nothing_is_refused() {
    for what in ["quote-older", "keep-recent-only", "shorten-long-results"] {
        let (code, found) = rules(&format!(
            "then:\n  - what: {what}\n    folds-into: one-summary\n"
        ));
        assert_eq!(code, 1, "{what}");
        assert_eq!(
            found,
            vec!["loader/a-fold-on-a-step-that-folds-nothing"],
            "{what}"
        );
    }
}

#[test]
fn each_new_line_is_held_to_its_words() {
    for (policy, rule) in [
        ("when-longer-than: banana\n", "schema/wrong-type"),
        ("then:\n  - what: quote-everything\n", "schema/wrong-type"),
        (
            "then:\n  - what: summarise-older\n    folds-into: many-summaries\n",
            "schema/wrong-type",
        ),
    ] {
        let (code, found) = rules(policy);
        assert_eq!(code, 1, "{policy}");
        assert!(found.iter().any(|r| r == rule), "{policy}: {found:?}");
    }
}
