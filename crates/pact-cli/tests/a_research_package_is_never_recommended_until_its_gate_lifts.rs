//! A research package checks like any other and is never recommended while
//! its gate is shut (docs/102 §5.1, §5.4 (2), §14 row 6; plan D8, §5 "a
//! research package bound by mistake"). On `tests/trees/serving-plan`,
//! where `far-split@1` (research) waits for `settings.layers.far-memory`.
//!
//! On site B at the cheapest, `far-split@1` ties with `one-pool@1` on price
//! and sorts first, so only the gate keeps it from winning: it is lost as
//! "research: checked and never bound", and `one-pool@1` wins.
//!
//! The gate lifts (D8) when a plugin installed into the engine lists the
//! token at `stable` or `plugin` exposure: with such a plugin for
//! `engine-a`, `far-split@1` on `engine-a` wins the same plan. That half
//! reads `pact_loader::serving::research::bindable`, whose lifting is slice
//! S7's (it passed against S7's `research.rs` as it stood in the tree).
//!
//! Mutation, measured: `recommend` not asking `research::bindable` (every
//! research draft taken as bindable) fails `while_the_gate_is_shut_research_loses`.

mod serving_support;

use serving_support::*;

const DEMAND: &str = "tests/trees/serving-plan/demand.json";

fn winner(v: &serde_json::Value) -> (String, String) {
    let c = &v["considered"][v["chosen"].as_u64().expect("a winner") as usize];
    (c["package"].as_str().unwrap().to_string(), c["engine"].as_str().unwrap().to_string())
}

#[test]
fn while_the_gate_is_shut_research_loses() {
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--cluster", "site-b", "--prefer", "cheapest", "--json"]).json();
    assert_eq!(winner(&v), ("one-pool@1".to_string(), "engine-a".to_string()));
    let research: Vec<&serde_json::Value> = v["considered"].as_array().unwrap().iter().filter(|c| c["package"] == "far-split@1").collect();
    assert_eq!(research.len(), 2, "composed on both engines whatever they list");
    for c in research {
        assert_eq!(c["won"], false);
        assert!(c["because"][0].as_str().unwrap().starts_with("research: checked and never bound"), "{c}");
        assert!(c["predicted"].as_array().unwrap().is_empty(), "never predicted, never ranked");
    }
    let draft = v["draft"].as_str().unwrap();
    assert!(draft.contains("value: \"far-split@1 on engine-a, small-24g of site-b (tp 2)\""), "{draft}");
}

#[test]
fn once_a_plugin_lists_the_token_the_gate_lifts() {
    let dst = fresh("plan-research");
    copy_tree(&tree("serving-plan"), &dst);
    let plugins = dst.join("records/engine-plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(
        plugins.join("far-memory.yaml"),
        "description: A plugin that lets engine-a hand every layer to a far memory. Illustrative.\n\
         build: {version: \"0.1\"}\n\
         versions:\n  - {engine: engine-a, range: \">=1.0\"}\n\
         tokens:\n  settings:\n    layers.far-memory:\n      source: the plugin's readme, settings (illustrative)\n      exposure: plugin\n",
    )
    .unwrap();
    let checked = check(&dst);
    assert!(checked.ok, "{}", checked.stdout);
    let demand = dst.join("demand.json");
    let v = plan(&dst, &["--demand", &demand.to_string_lossy(), "--cluster", "site-b", "--prefer", "cheapest", "--json"]).json();
    assert_eq!(winner(&v), ("far-split@1".to_string(), "engine-a".to_string()), "{}", serde_json::to_string_pretty(&v).unwrap());
    let still = v["considered"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["package"] == "far-split@1" && c["engine"] == "engine-b")
        .unwrap();
    assert!(still["because"][0].as_str().unwrap().starts_with("research"), "the plugin is installed into engine-a only: {still}");
}
