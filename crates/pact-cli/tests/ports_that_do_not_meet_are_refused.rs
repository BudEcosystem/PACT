//! **Ports that do not meet are refused** (docs/102 §4.4, §7.2, §7.4 V19;
//! plan §3.3): every work has an `in` and an `out` port per payload, typed by
//! the payload token's `attributes:`, each valued from the pool that runs
//! the work and the model it loads. Engine state carries a fingerprint of the
//! state it is. A route step across two pools hands a payload from one port
//! to the other, and when an attribute both ends know differs — two number
//! formats, two block sizes — the receiver would read the state wrong: the
//! checker refuses it at the route step as `serving/ports-that-do-not-meet`,
//! naming the attribute and both values. What one end does not know decides
//! nothing (`compatible: unknown`).
//!
//! Fixture: `tests/trees/serving-resolved/deployments/chat-ports` — kept
//! state handed from a reading pool to a writing pool, both holding it in the
//! checkpoint's number format, the block size and fingerprint read from the
//! model row.
//!
//! Mutations, measured (each in a copy of the tree, restored after; in
//! `crates/pact-loader/src/serving/resolved/ports.rs`):
//! - `meet` comparing payload types only (every known attribute agreed):
//!   `two_number_formats_do_not_meet` and `two_block_sizes_do_not_meet` fail;
//! - `attribute` not reading `precision.<payload>` (the checkpoint's format
//!   on both ends): `two_number_formats_do_not_meet` fails;
//! - `attribute` not reading the pool's settings:
//!   `two_block_sizes_do_not_meet` and
//!   `what_one_end_does_not_know_decides_nothing` fail;
//! - `meet` treating an attribute one end does not know as agreed:
//!   `what_one_end_does_not_know_decides_nothing` fails;
//! - `same_engine` never holding:
//!   `one_engine_build_on_both_ends_agrees_on_what_neither_sets` fails;
//! - no `answer` port at the work the route answers from:
//!   `every_work_has_typed_ports` fails.

mod serving_support;

use serde_json::Value;
use serving_support::*;

const DEPLOYMENT: &str = "deployments/chat-ports/deployment.yaml";

fn compiled(path: impl AsRef<std::path::Path>) -> Value {
    let r = compile(path);
    assert!(r.ok(), "{}", r.stderr);
    r.json()
}

fn port<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["works"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|w| w["ports"].as_array().unwrap())
        .find(|p| p["id"] == id)
        .unwrap_or_else(|| panic!("no port {id}"))
}

fn cut(v: &Value) -> &Value {
    v["edges"].as_array().unwrap().iter().find(|e| e["family"] == "cut").unwrap()
}

#[test]
fn every_work_has_typed_ports() {
    let v = compiled(tree("serving-resolved").join("deployments/chat-ports"));
    let ids: Vec<&str> = v["works"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|w| w["ports"].as_array().unwrap())
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "chat-ports#work/read-input:in/request",
            "chat-ports#work/read-input:out/kv",
            "chat-ports#work/write-output:in/kv",
            "chat-ports#work/write-output:out/answer",
        ]
    );
    let out = port(&v, "chat-ports#work/read-input:out/kv");
    assert_eq!(out["direction"], "out");
    assert_eq!(out["cadence"], "request");
    assert_eq!(out["attributes"]["number-format"], "bf16");
    assert_eq!(out["attributes"]["block-size"], "16", "from the model row's facts");
    assert_eq!(out["attributes"]["model-fingerprint"], "chat-model-a@2026-11");
    assert!(out["fingerprint"].as_str().unwrap().starts_with("sha256:"), "engine state carries its fingerprint");
    assert_eq!(out["unknown"], serde_json::json!([]), "every part known");
    assert_eq!(port(&v, "chat-ports#work/write-output:out/answer")["cadence"], "step", "the answer streams");
    assert_eq!(cut(&v)["compatible"], "yes");
}

#[test]
fn two_number_formats_do_not_meet() {
    let fp8 = edited("serving-resolved", DEPLOYMENT, "precision: {kv: bf16}", "precision: {kv: fp8}");
    let out = check(&fp8);
    assert_refused(&out, "serving/ports-that-do-not-meet");
    let said = &out.stdout;
    assert!(said.contains("'number-format' is 'fp8' on 'readers'"), "{said}");
    assert!(said.contains("'bf16' on 'writers'"), "{said}");
    assert!(said.contains("pools.readers.precision.kv"), "says where each was read: {said}");
    assert!(said.contains(&format!("{DEPLOYMENT}:")), "at the route step: {said}");
    let line = said.lines().find(|l| l.contains("-->") && l.contains(DEPLOYMENT)).unwrap();
    let text = std::fs::read_to_string(std::path::Path::new(&fp8).join(DEPLOYMENT)).unwrap();
    let n: usize = line.rsplit(':').nth(1).unwrap().parse().unwrap();
    assert!(text.lines().nth(n - 1).unwrap().contains("from: read-input, to: write-output"), "{line}");
    // Both ends in the same format meet again.
    let both = edited_all(
        "serving-resolved",
        &[
            (DEPLOYMENT, "precision: {kv: bf16}", "precision: {kv: fp8}"),
            (DEPLOYMENT, "    unit: {devices-per-pod: 1, parallel: {tp: 1}}", "    precision: {kv: fp8}\n    unit: {devices-per-pod: 1, parallel: {tp: 1}}"),
        ],
    );
    assert_eq!(check(&both).count("serving/ports-that-do-not-meet"), 0);
}

#[test]
fn two_block_sizes_do_not_meet() {
    let wider = edited(
        "serving-resolved",
        DEPLOYMENT,
        "    precision: {kv: bf16}",
        "    precision: {kv: bf16}\n    settings: {cache.block-size: \"32\"}",
    );
    let out = check(&wider);
    assert_refused(&out, "serving/ports-that-do-not-meet");
    assert!(out.stdout.contains("'block-size' is '32' on 'readers'"), "{}", out.stdout);
    assert!(out.stdout.contains("'16' on 'writers'"), "{}", out.stdout);
}

#[test]
fn an_engine_state_one_end_does_not_know_is_refused() {
    // The row says no block size: the writers' end knows none, the readers'
    // end writes one. Unknown — and the cache is the engine's own state,
    // which only an engine shown to be in the same state may read: refused.
    let unknown = edited_all(
        "serving-resolved",
        &[
            ("catalog.yaml", "      block-size: \"16\"\n", ""),
            (DEPLOYMENT, "    precision: {kv: bf16}", "    precision: {kv: bf16}\n    settings: {cache.block-size: \"32\"}"),
        ],
    );
    let out = check(&unknown);
    assert_eq!(out.count("serving/ports-that-do-not-meet"), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'block-size' is not known on both ends"), "{}", out.stdout);
}

#[test]
fn one_engine_build_on_both_ends_agrees_on_what_neither_sets() {
    // The worked examples' prefill and decode pools run one engine build on
    // one class: what neither sets is the engine's own on both.
    let v = compiled(example().join("deployments/chat-b-pd"));
    assert_eq!(cut(&v)["compatible"], "yes");
    let p = port(&v, "chat-b-pd#work/read-prompt:out/kv");
    assert_eq!(p["attributes"]["layout"], "unknown", "the port still says it does not know the value");
}
