//! docs/102 §5.4 (9), docs/101 §7.4 (plan D2, §4.2): a binding whose agent
//! line has `served-as` naming this deployment, agreed against the
//! workspace as it is, makes `pact ir` lower the agent's loop stage onto
//! the works the deployment's fork pins (skipping L1 and L2; `approximate`
//! with no meters or labels of its own when no rewrite is named) and
//! record a choice at the stage — the agent runs the loop, or served by the
//! deployment — the binding its one writer; the served one is chosen only
//! once a passing verdict of the served form is filed (none is here, so the
//! agent runs its loop; `answer_more_than_once_…` files one).
//!
//! Fixture: `tests/trees/serving-ir-agent`, its binding's
//! `workspace-digest` set to the desk's digest. With the binding agreeing,
//! V14 holds on the stage's and the served call's lowerings, and the only
//! refusals are V15's for the three ceilings no rewrite meters (integration,
//! S2-R4 and S6-R3; mutation, measured: leaving the route or the model's
//! works unlabelled in `build::lower` fails the origin and refusal
//! assertions with `ir/an-origin-label-lost-in-lowering`).
//!
//! Owner: slice S2 of phases 5-6. Drives `pact ir` (slice S1's command, and
//! S1's fork hyperedge and work nodes): passes after integration. Mutations
//! measured on the builder
//! (`build::upper::tests::a_served_loop_is_lowered_through_the_fork_unless_the_workspace_moved`):
//! not comparing the binding's digest with the workspace's fails its
//! refused half; the lowering half is asserted there on a hand-built fork.

mod serving_support;

use serving_support::{edited, ir, run_in};

const STALE: &str = "sha256:3b0c7a0e9d55f1f2c4e7a8b6d1e0f9a2c3b4d5e6f7a8b9c0d1e2f3a4b5c6d7e8";
const STAGE: &str = "desk@ws#loops.three-tries.steps.attempt";

#[test]
fn the_stage_is_realised_by_the_deployments_fork_and_chosen_only_when_vouched_for() {
    let digest = run_in(None, &["demand", "tests/trees/serving-ir-agent/desk", "--json"]).json()["digest"].as_str().unwrap().to_string();
    let copy = std::path::PathBuf::from(edited("serving-ir-agent", "bindings/desk.yaml", STALE, &digest));
    let run = ir(
        copy.join("deployments/tries-a"),
        &["--workspace", &copy.join("desk").to_string_lossy(), "--traces", &copy.join("desk-run.json").to_string_lossy(), "--json"],
    );
    let out = run.json();
    let lowering = out["lowerings"].as_array().unwrap().iter().find(|l| l["from"] == STAGE).unwrap_or_else(|| panic!("{}", out["lowerings"]));
    let to: Vec<&str> = lowering["to"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
    assert!(to.contains(&"tries-a#work/attempt"), "{to:?}");
    assert!(to.iter().all(|t| t.starts_with("tries-a#work/")), "{to:?}");
    assert_eq!(lowering["skipped"], serde_json::json!(["L1", "L2"]));
    assert_eq!(lowering["obligation"], "approximate");
    assert!(to.contains(&"tries-a#work/combine"), "the work the served form answers from realises the stage too: {to:?}");
    assert_eq!(lowering["answered-by"], serde_json::json!(["tries-a#work/combine"]));
    let choice = out["choices"].as_array().unwrap().iter().find(|c| c["at"] == STAGE).unwrap();
    // The served form stays an alternative, legal, and is not chosen: no
    // verdict of it is filed (doc 101 §7.4).
    assert_eq!(choice["chosen"], 0);
    assert_eq!(choice["alternatives"][1]["value"], "served by tries-a");
    assert_eq!(choice["alternatives"][1]["legal"], true);
    assert!(choice["alternatives"][1]["why"].as_str().is_some_and(|w| w.contains("no passing verdict")), "{choice:#}");
    assert_eq!(choice["alternatives"][1]["lowering"], lowering["id"]);
    assert!(out["refusals"].as_array().unwrap().iter().all(|r| r["rule"] != "ir/a-reference-whose-workspace-moved"));
    // V14 binds on both lowerings: the stage and the served call carry the
    // model's origin label, and so do the route and the works on a pool that
    // loads a model, so no label is lost once the binding agrees. V15 still
    // refuses, rightly: no rewrite is named, so the served form names no
    // meter for the agent's three ceilings.
    let node = |id: &str| out["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).cloned().unwrap_or_else(|| panic!("no node {id}"));
    assert_eq!(node(STAGE)["origin"], serde_json::json!(["model"]));
    assert_eq!(node("tries-a#route")["origin"], serde_json::json!(["model"]));
    assert_eq!(node("tries-a#work/attempt")["origin"], serde_json::json!(["model"]));
    let rules: Vec<&str> = out["refusals"].as_array().unwrap().iter().filter_map(|r| r["rule"].as_str()).collect();
    assert_eq!(rules, ["ir/a-meter-lost-in-lowering"; 3], "{}", run.stderr);
    assert!(out["refusals"].as_array().unwrap().iter().all(|r| r["path"].as_str().is_some_and(|p| p.contains(STAGE))), "{}", out["refusals"]);
}
