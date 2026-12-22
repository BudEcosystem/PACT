//! docs/102 §7.3 "The prompt-cache edge" (plan §4.2, D3): for a call this
//! deployment serves, `pact ir` holds a `shares-prefix` hyperedge pinning
//! the call, its stable start — the agent's instructions and the manifests
//! of the tools it may call, referenced (AD-38's `cache-boundaries:` is not
//! a field, so the boundaries are derived references) — and every L3 keep
//! found by a prefix. Its `stability` is `stable` only when every step of
//! the trace said `prefix-tokens`; with no trace, or a step that did not
//! say, it is `unknown`, never `stable` (plan §5; `pact ir` takes a
//! workspace only with its trace). Its `salt` is each keep's
//! `kept-apart-by`.
//!
//! Fixture: `tests/trees/serving-ir-agent` (`tries-a` keeps `prompts`,
//! `found-by: prefix`, `kept-apart-by: tenant`).
//!
//! Owner: slice S2 of phases 5-6. Drives `pact ir` (slice S1's command, and
//! S1's keep nodes): passes after integration. Mutations measured on the
//! builder (`build::upper::tests::the_prompt_cache_edge_pins_the_start_and_the_prefix_keeps`):
//! an unknown reuse called `stable` fails this.

mod serving_support;

use serving_support::{edited, ir, tree};

/// The one `shares-prefix` edge of `pact ir` over the catalogue at `root`.
fn edge(root: &std::path::Path) -> serde_json::Value {
    let out = ir(
        root.join("deployments/tries-a"),
        &["--workspace", &root.join("desk").to_string_lossy(), "--traces", &root.join("desk-run.json").to_string_lossy(), "--json"],
    )
    .json();
    let edges: Vec<serde_json::Value> = out["hyperedges"].as_array().unwrap().iter().filter(|h| h["kind"] == "shares-prefix").cloned().collect();
    assert_eq!(edges.len(), 1, "one served call, one edge: {}", out["hyperedges"]);
    edges[0].clone()
}

#[test]
fn the_edge_joins_the_calls_stable_start_to_the_keep_found_by_prefix() {
    let e = edge(&tree("serving-ir-agent"));
    assert_eq!(e["pins"]["call"], serde_json::json!(["desk@ws#call/solver/text-model-a"]));
    assert_eq!(e["pins"]["start"], serde_json::json!(["desk@ws#agents.solver", "desk@ws#tools.records"]));
    assert_eq!(e["pins"]["keeps"], serde_json::json!(["tries-a#keep/prompts"]));
    assert_eq!(e["attrs"]["stable-start"], serde_json::json!(["agents.solver.instructions", "tools.records"]));
    assert_eq!(e["attrs"]["stability"], "stable");
    assert_eq!(e["attrs"]["salt"], serde_json::json!({"prompts": "tenant"}));
}

#[test]
fn a_step_that_does_not_say_its_prefix_makes_the_start_unknown_never_stable() {
    let copy = edited(
        "serving-ir-agent",
        "desk-run.json",
        r#""prefix-tokens": 2100, "started-at-ms": 0, "ended-at-ms": 4100"#,
        r#""started-at-ms": 0, "ended-at-ms": 4100"#,
    );
    let e = edge(std::path::Path::new(&copy));
    assert_eq!(e["attrs"]["stability"], "unknown");
    assert!(e["attrs"].get("reuse").is_none(), "no reuse is estimated");
}
