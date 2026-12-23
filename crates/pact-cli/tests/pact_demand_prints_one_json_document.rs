//! `pact demand --json` prints one JSON document on stdout and nothing
//! else; the same workspace and trace print the same bytes every time
//! (plan §2.3, §3.7). Without a trace it prints only what the tree says, and
//! every measured line says `no trace`.
//!
//! Mutation, measured: printing a line before the JSON fails
//! `the_json_is_the_whole_of_stdout`; putting the process id in the JSON
//! fails `two_runs_print_the_same_bytes`; an empty reason for a measured line
//! with no trace fails `without_a_trace_only_the_tree_speaks`; not calling
//! `figures::bind` fails `against_a_catalogue_each_demand_is_bound`.

mod serving_support;

use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

#[test]
fn the_json_is_the_whole_of_stdout() {
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--json"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let v: serde_json::Value = serde_json::from_str(&r.stdout).expect("one JSON document");
    assert_eq!(v["workspace"], "refund-desk");
    assert!(v["digest"].as_str().unwrap().starts_with("sha256:"));
    assert_eq!(v["runs"], 6);
    let agents: Vec<&str> = v["demands"].as_array().unwrap().iter().map(|d| d["agent"].as_str().unwrap()).collect();
    assert_eq!(agents, ["fraud-checker", "policy-checker", "refund-desk"]);
    let desk = &v["demands"][2];
    assert_eq!(desk["turns"]["gap-seconds"]["p95"], 45.0);
    assert_eq!(desk["implied"], serde_json::json!(["first-reply-within"]));
    assert_eq!(desk["requirements"]["tool-calling"], "yes");
    assert!(r.stderr.is_empty(), "{}", r.stderr);
}

#[test]
fn two_runs_print_the_same_bytes() {
    let args = ["demand", "examples/refund-desk", "--traces", TRACE, "--against", "examples/serving/deployments/chat-b-pd", "--json"];
    let a = run_in(None, &args);
    let b = run_in(None, &args);
    assert_eq!(a.code, 0, "{}", a.stderr);
    assert_eq!(a.stdout, b.stdout);
}

#[test]
fn without_a_trace_only_the_tree_speaks() {
    let v = run_json(&["demand", "examples/refund-desk", "--agent", "refund-desk"]);
    let d = &v["demands"][0];
    for line in ["requests", "turns", "reuse", "totals"] {
        assert_eq!(d["unknown"][line], "no trace", "{line}: {d}");
    }
    assert_eq!(d["requests"], serde_json::json!([]));
    assert!(d["turns"].is_null() && d["reuse"].is_null());
    assert_eq!(d["promises"]["finishes-within"], "30s");
    assert_eq!(v["runs"], serde_json::Value::Null);
}

/// `--against` a catalogue binds each demand there (`figures::bind`), and
/// `--model` without a catalogue is a misuse.
#[test]
fn against_a_catalogue_each_demand_is_bound() {
    let v = run_json(&["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", "examples/serving", "--model", "chat-model-b"]);
    let bind = &v["demands"][0]["bind"];
    assert_eq!(bind["row"], "chat-model-b", "{bind}");
    assert!(bind["binds"].is_boolean());
    let r = run_in(None, &["demand", "examples/refund-desk", "--model", "chat-model-b"]);
    assert_eq!(r.code, 2);
    assert_eq!(r.told.iter().filter(|(_, rule)| rule == "cli/a-model-with-nothing-to-bind-against").count(), 1, "{}", r.stderr);
}
