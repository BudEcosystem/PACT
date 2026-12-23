//! docs/102 §7.1 row L1, docs/101 §5.1 (plan §4.2, §5 "a call this
//! deployment does not serve"): `pact ir` with a workspace and its trace
//! holds one L1 call per demand `pact demand` derives — one per agent and
//! model, `derived`, its request shapes, turns, reuse, rounds, requirements
//! and promises those of the demand, with the tools the agent may call and
//! the media it sends — each realised from its agent (exact). A call whose
//! model row names this deployment under `served-by` is realised by the
//! deployment's route (exact, the route's meters, `model → model`); any
//! other call is said in a note and not lowered.
//!
//! Fixture: `tests/trees/serving-ir-agent` (`solver` on `text-model-a`,
//! served by `tries-a`; `helper` on `text-model-b`, served by `plain-b`).
//!
//! Owner: slice S2 of phases 5-6. Drives `pact ir` (slice S1's command, and
//! S1's route node): passes after integration. Mutations measured on the
//! builder (`crates/pact-ir/tests/upper_calls_and_a_moved_reference.rs`,
//! `build::upper::tests::a_call_is_lowered_onto_the_route_only_when_this_deployment_serves_it`):
//! a call keyed by its agent alone, a call's request shapes dropped from its
//! attributes, lowering a call another deployment serves, or billing tool
//! calls at the route, fails this.

mod serving_support;

use serving_support::{ir, repo, run_in};

const TREE: &str = "tests/trees/serving-ir-agent";

#[test]
fn every_demand_is_one_call_and_only_a_served_call_reaches_the_route() {
    let ws = format!("{TREE}/desk");
    let trace = format!("{TREE}/desk-run.json");
    let demand = run_in(None, &["demand", &ws, "--traces", &trace, "--json"]).json();
    let out = ir(repo().join(TREE).join("deployments/tries-a"), &["--workspace", &ws, "--traces", &trace, "--json"]).json();
    let nodes = out["nodes"].as_array().unwrap();
    let calls: Vec<&serde_json::Value> = nodes.iter().filter(|n| n["level"] == "L1").collect();
    let demands = demand["demands"].as_array().unwrap();
    assert_eq!(calls.len(), demands.len());
    for d in demands {
        let id = format!("desk@ws#call/{}/{}", d["agent"].as_str().unwrap(), d["model"].as_str().unwrap());
        let call = calls.iter().find(|c| c["id"] == id.as_str()).unwrap_or_else(|| panic!("no call {id}"));
        assert_eq!(call["status"], "derived");
        for key in ["requests", "turns", "reuse", "rounds", "requirements", "promises", "totals"] {
            assert_eq!(call["attrs"][key], d[key], "{id}: {key} is the demand's");
        }
        assert_eq!(call["attrs"]["tools"], serde_json::json!(["records"]));
        let from_agent = out["lowerings"].as_array().unwrap().iter().find(|l| l["to"] == serde_json::json!([id])).expect("realised from its agent");
        assert_eq!(from_agent["from"], format!("desk@ws#agents.{}", d["agent"].as_str().unwrap()));
        assert_eq!(from_agent["obligation"], "exact");
    }
    let lowered = |from: &str| out["lowerings"].as_array().unwrap().iter().filter(|l| l["from"] == from).cloned().collect::<Vec<_>>();
    let served = lowered("desk@ws#call/solver/text-model-a");
    assert_eq!(served.len(), 1);
    assert_eq!(served[0]["to"], serde_json::json!(["tries-a#route"]));
    assert_eq!(served[0]["origin"], serde_json::json!({"model": "model"}));
    assert_eq!(served[0]["meters"], serde_json::json!({"steps-at-most": "attempts", "tokens-at-most": "tokens"}));
    assert!(lowered("desk@ws#call/helper/text-model-b").is_empty());
    assert!(
        out["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().starts_with("a call this deployment does not serve: 'helper'")),
        "{}",
        out["notes"]
    );
}
