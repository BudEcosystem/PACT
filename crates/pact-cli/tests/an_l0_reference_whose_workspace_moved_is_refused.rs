//! docs/102 §5.4 (9), §7.1 (plan §4.2, §5 "L0 references to a workspace
//! whose digest moved"): a binding's `served-as` was agreed against one
//! digest of the workspace; once the workspace moves, `pact ir` refuses the
//! reference (`ir/a-reference-whose-workspace-moved`) naming both digests,
//! makes no lowering of the stage — the agent runs its own loop — and
//! records the choice at the stage with the agent's loop chosen. Proposing
//! the pushdown again (the binding agreed against the workspace as it is)
//! lifts the refusal.
//!
//! Fixture: `tests/trees/serving-ir-agent`, whose `bindings/desk.yaml`
//! carries a stale `workspace-digest`.
//!
//! Owner: slice S2 of phases 5-6. Drives `pact ir` (slice S1's command):
//! passes after integration. Mutations measured on the builder underneath
//! (`build::upper::tests::a_served_loop_is_lowered_through_the_fork_unless_the_workspace_moved`,
//! `crates/pact-ir/tests/upper_calls_and_a_moved_reference.rs`): not
//! comparing the binding's `workspace-digest` with the workspace's digest
//! (so the moved stage is lowered and nothing refused) fails this.

mod serving_support;

use serving_support::{edited, ir, run_in, tree};

const STALE: &str = "sha256:3b0c7a0e9d55f1f2c4e7a8b6d1e0f9a2c3b4d5e6f7a8b9c0d1e2f3a4b5c6d7e8";
const RULE: &str = "ir/a-reference-whose-workspace-moved";
const STAGE: &str = "desk@ws#loops.three-tries.steps.attempt";

fn run(root: &std::path::Path) -> (serving_support::Run, serde_json::Value) {
    let r = ir(
        root.join("deployments/tries-a"),
        &["--workspace", &root.join("desk").to_string_lossy(), "--traces", &root.join("desk-run.json").to_string_lossy(), "--json"],
    );
    let json = r.json();
    (r, json)
}

fn moved(json: &serde_json::Value) -> Vec<&serde_json::Value> {
    json["refusals"].as_array().unwrap().iter().filter(|r| r["rule"] == RULE).collect()
}

#[test]
fn a_moved_workspace_is_refused_naming_both_digests_and_its_loop_is_not_lowered() {
    let digest = run_in(None, &["demand", "tests/trees/serving-ir-agent/desk", "--json"]).json()["digest"].as_str().unwrap().to_string();
    let (r, json) = run(&tree("serving-ir-agent"));
    assert_eq!(r.code, 1, "a refusal in the IR exits 1: {}", r.stderr);
    let refused = moved(&json);
    assert_eq!(refused.len(), 1, "{}", json["refusals"]);
    let text = refused[0].to_string();
    assert!(text.contains(STALE) && text.contains(&digest), "both digests are named: {text}");
    assert!(json["lowerings"].as_array().unwrap().iter().all(|l| l["from"] != STAGE), "the agent runs its own loop");
    let choice = json["choices"].as_array().unwrap().iter().find(|c| c["at"] == STAGE).expect("a choice at the stage");
    assert_eq!(choice["chosen"], 0);
}

#[test]
fn agreeing_again_against_the_workspace_as_it_is_lifts_the_refusal() {
    let digest = run_in(None, &["demand", "tests/trees/serving-ir-agent/desk", "--json"]).json()["digest"].as_str().unwrap().to_string();
    let copy = edited("serving-ir-agent", "bindings/desk.yaml", STALE, &digest);
    let (_, json) = run(std::path::Path::new(&copy));
    assert!(moved(&json).is_empty(), "{}", json["refusals"]);
}
