//! `pact walk <DEPLOYMENT> [--json]` prints the route walker's plan of one
//! deployment (plan §3.7; docs/102 §6.6, §6.8): every hop with its pools,
//! its dispatch and the fields it sets, every scorer and how it is answered,
//! the fallback when the picker is down, and what is billed.
//!
//! Conventions held: `--json` prints one JSON document on stdout and nothing
//! else; the same deployment walks to the same bytes; exit 0 with no
//! refusal; a path that is no deployment's folder is a misuse (exit 2); a
//! deployment its catalogue refuses is not walked (exit 1, nothing on
//! stdout).
//!
//! Mutation, measured: `run` keeping the foundation's stub (a refusal, exit
//! 2) fails every test here.

mod serving_support;

use serving_support::*;

const CHAT_B_PD: &str = "examples/serving/deployments/chat-b-pd";

#[test]
fn chat_b_pd_walks_one_hop_over_its_connector() {
    let plan = run_json(&["walk", CHAT_B_PD]);
    assert_eq!(plan["deployment"], "chat-b-pd");
    let hops = plan["hops"].as_array().unwrap();
    assert_eq!(hops.len(), 1);
    let h = &hops[0];
    assert_eq!((h["from-pool"].as_str(), h["to-pool"].as_str()), (Some("readers"), Some("writers")));
    assert_eq!(h["carries"], "kv");
    assert_eq!(h["pairs-within"], "revision");
    assert_eq!(h["dispatch"]["kind"], "protocol");
    assert_eq!(h["dispatch"]["dispatch"], "sequential-forward");
    assert_eq!(h["bills"], "prompt");
    assert_eq!(plan["billing"], serde_json::json!({"prompt": 1}));
    assert_eq!(plan["when-the-picker-is-down"], "refuse");
    assert_eq!(plan["refusals"], serde_json::json!([]));
}

#[test]
fn hops_and_scorers_are_sorted() {
    let plan = run_json(&["walk", CHAT_B_PD]);
    let scorers: Vec<&str> = plan["choosers"].as_array().unwrap().iter().filter_map(|c| c["scorer"].as_str()).collect();
    let mut sorted = scorers.clone();
    sorted.sort_unstable();
    assert_eq!(scorers, sorted);
    assert_eq!(scorers.len(), 3);
}

#[test]
fn the_text_says_one_line_per_hop() {
    let r = run_in(None, &["walk", CHAT_B_PD]);
    assert!(r.ok(), "{}", r.stderr);
    let hops: Vec<&str> = r.stdout.lines().filter(|l| l.starts_with("hop ")).collect();
    assert_eq!(hops.len(), 1, "{}", r.stdout);
    assert!(hops[0].contains("read-prompt on readers -> write-answer on writers") && hops[0].contains("sequential-forward over"), "{}", hops[0]);
    assert!(r.stdout.lines().any(|l| l == "billed: prompt by 1 step(s)"), "{}", r.stdout);
    assert!(r.stderr.is_empty(), "{}", r.stderr);
}

#[test]
fn a_walk_is_the_same_bytes_every_time() {
    let a = run_in(None, &["walk", CHAT_B_PD, "--json"]);
    let b = run_in(None, &["walk", CHAT_B_PD, "--json"]);
    assert!(a.ok() && b.ok());
    assert_eq!(a.stdout, b.stdout);
    assert!(a.stderr.is_empty(), "--json prints nothing else: {}", a.stderr);
}

#[test]
fn a_path_that_is_no_deployment_is_a_misuse() {
    let r = run_in(None, &["walk", "examples/serving", "--json"]);
    assert_eq!(r.code, 2, "{}", r.stderr);
    assert_eq!(r.count("cli/walk-needs-a-deployment"), 1, "{}", r.stderr);
    assert!(r.stdout.is_empty());
}

#[test]
fn a_refused_deployment_is_not_walked() {
    let path = edited_example(&[("deployments/chat-b-pd/deployment.yaml", "engine: token-engine-b", "engine: no-such-engine")]);
    let r = run_in(None, &["walk", &format!("{path}/deployments/chat-b-pd"), "--json"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.stdout.is_empty(), "{}", r.stdout);
}
