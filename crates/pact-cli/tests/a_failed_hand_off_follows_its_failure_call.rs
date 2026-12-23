//! A failed hand-off follows its failure call (docs/102 §6.6
//! `on-producer-failure`, §10 "KV transfer fails mid-hand-off").
//!
//! When the producer's request of a hand-off fails, what happens to the
//! consumer's is the entry's `on-producer-failure`: `fail-consumer` (also
//! what nothing written means: the walker holds both requests and fails the
//! consumer's), `abort-consumer` with the call that aborts it on the
//! consumer's engine, `retry`, or `recompute` (the consumer does the
//! producer's work again). The walker's plan carries the policy and the call
//! as the record writes them; `recompute` is refused where the consumer's
//! pool cannot run the producer's work, under
//! `serving/a-recompute-the-receiver-cannot-run` (docs/102 §10: recompute
//! only where the receiver can run it).
//!
//! Fixtures: `tests/trees/serving-connectors` (a connector that aborts the
//! consumer with an HTTP call, and one that fails it) and
//! `tests/trees/serving-walker`'s `paired`, each laid over a copy of
//! `examples/serving`.
//!
//! Mutation, measured: reading no call (`failure_call` always `None`) fails
//! `an_abort_is_planned_with_its_call`; planning every failure as
//! `fail-consumer` fails it too and `a_recompute_needs_a_receiver_that_can_run_the_work`;
//! dropping the `can-run` comparison fails the latter's refusal assertion.

mod serving_support;

use std::path::{Path, PathBuf};

use serde_json::Value;
use serving_support::*;

fn laid(tree_name: &str, changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh(tree_name);
    copy_tree(&example(), &dst);
    copy_tree(&tree(tree_name), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst
}

/// The connectors tree with only the plugin whose text holds `holding`
/// installed, its entry named on the hand-off.
fn connector(holding: &str) -> PathBuf {
    let root = laid("serving-connectors", &[]);
    let dir = root.join("records/engine-plugins");
    let mut key = None;
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        if text.contains(holding) {
            let line = text.lines().find(|l| l.trim_start().starts_with("kv/")).unwrap();
            key = Some(line.trim().trim_end_matches(':').to_string());
        } else {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    let key = key.unwrap_or_else(|| panic!("a plugin holding {holding:?}"));
    let d = root.join("deployments/chat-pd-connectors/deployment.yaml");
    let text = std::fs::read_to_string(&d).unwrap();
    let at = text.find("protocol: ").unwrap() + "protocol: ".len();
    let end = at + text[at..].find('}').unwrap();
    std::fs::write(&d, format!("{}{key}{}", &text[..at], &text[end..])).unwrap();
    root
}

fn walk(root: &Path, deployment: &str) -> (Run, Value) {
    assert_clean(&check_with(&["--deny-warnings"], root));
    let dir = root.join("deployments").join(deployment).to_string_lossy().into_owned();
    let json = run_in(None, &["walk", &dir, "--json"]);
    let text = run_in(None, &["walk", &dir]);
    assert_eq!(json.code, text.code);
    let plan = json.json();
    (text, plan)
}

#[test]
fn an_abort_is_planned_with_its_call() {
    let (text, plan) = walk(&connector("then: abort-consumer"), "chat-pd-connectors");
    assert!(text.ok(), "{}", text.stderr);
    let d = &plan["hops"][0]["dispatch"];
    assert_eq!(d["on-producer-failure"], "abort-consumer", "{d}");
    assert_eq!(d["failure-call"], serde_json::json!({"verb": "abort-consumer", "shape": "http"}));
    assert!(text.stdout.contains("on producer failure: abort-consumer by http POST /abort_request; body: /abort_all = literal false"), "{}", text.stdout);
}

#[test]
fn a_failed_producer_fails_the_consumer_when_the_entry_says_so() {
    let (text, plan) = walk(&connector("then: fail-consumer"), "chat-pd-connectors");
    assert!(text.ok(), "{}", text.stderr);
    let d = &plan["hops"][0]["dispatch"];
    assert_eq!(d["on-producer-failure"], "fail-consumer");
    assert_eq!(d["failure-call"], Value::Null);
}

#[test]
fn nothing_written_fails_the_consumer() {
    let (text, plan) = walk(&laid("serving-walker", &[]), "paired");
    assert!(text.ok(), "{}", text.stderr);
    assert_eq!(plan["hops"][0]["dispatch"]["on-producer-failure"], "fail-consumer");
}

#[test]
fn a_recompute_needs_a_receiver_that_can_run_the_work() {
    let recompute = (
        "engines/walk-engine.yaml",
        "    consumer-request:\n",
        "    on-producer-failure: {then: recompute}\n    consumer-request:\n",
    );
    let rule = "serving/a-recompute-the-receiver-cannot-run";
    let (text, plan) = walk(&laid("serving-walker", &[recompute]), "paired");
    assert_eq!(plan["hops"][0]["dispatch"]["on-producer-failure"], "recompute");
    assert_eq!(text.code, 1, "{}", text.stdout);
    assert_eq!(text.count(rule), 1, "{}", text.stderr);

    let can_run = ("deployments/paired/deployment.yaml", "    can-run: [write-answer]", "    can-run: [read-prompt, write-answer]");
    let (text, plan) = walk(&laid("serving-walker", &[recompute, can_run]), "paired");
    assert!(text.ok(), "{}", text.stderr);
    assert_eq!(text.count(rule), 0);
    assert_eq!(plan["hops"][0]["dispatch"]["on-producer-failure"], "recompute");
}
