//! `pact plan` reads its demand from `pact demand --json`'s output
//! (`--demand`) or derives it from a workspace and its trace as `pact
//! demand` does (`--workspace --traces --agent`), and both plan the same
//! (plan §2.2). On the refund desk's trace (`tests/trees/serving-demand`)
//! against `tests/trees/serving-plan`, serving `chat-model-x` (`--model`:
//! the desk's model is unpinned). The volume is never read: a demand that
//! carries an arrival rate is refused.
//!
//! Mutations, measured: reading each request shape's `p95` from its
//! `typical` (in `read_demands`) fails `a_file_and_a_workspace_plan_the_same`
//! (the measured first reply moves); taking the first of several demands
//! without `--agent` fails `several_demands_need_an_agent`.

mod serving_support;

use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

#[test]
fn a_file_and_a_workspace_plan_the_same() {
    let demand = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--json"]);
    assert_eq!(demand.code, 0, "{}", demand.stderr);
    let file = fresh("plan-demand").join("demand.json");
    std::fs::write(&file, &demand.stdout).unwrap();
    let common = ["--model", "chat-model-x", "--json"];
    let mut from_file = vec!["--demand", file.to_str().unwrap(), "--agent", "refund-desk"];
    from_file.extend(common);
    let mut from_workspace = vec!["--workspace", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk"];
    from_workspace.extend(common);
    // The desk calls tools, so an engine that reads its calls is asked for.
    let reads = "\nparsers:\n  tool-calls:\n    json-calls: {source: \"the engine's manual, readers (illustrative)\"}\nmetrics:\n";
    let site = edited_all("serving-plan", &[("engines/engine-a.yaml", "\nmetrics:\n", reads), ("engines/engine-b.yaml", "\nmetrics:\n", reads)]);
    let a = plan(&site, &from_file);
    let b = plan(&site, &from_workspace);
    assert_eq!(a.code, 0, "{}", a.stderr);
    assert_eq!(b.code, 0, "{}", b.stderr);
    let (a, b) = (a.json(), b.json());
    assert_eq!(a["considered"], b["considered"]);
    assert_eq!(a["draft"], b["draft"]);
    // The desk's promises are the draft's; its volume is nowhere.
    let draft = a["draft"].as_str().unwrap();
    assert!(draft.contains("first-reply-within: 1s"), "{draft}");
    assert!(!draft.contains("arrivals"), "{draft}");
}

#[test]
fn several_demands_need_an_agent() {
    let demand = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--json"]);
    let file = fresh("plan-demands").join("demand.json");
    std::fs::write(&file, &demand.stdout).unwrap();
    let r = plan(tree("serving-plan"), &["--demand", file.to_str().unwrap(), "--model", "chat-model-x"]);
    assert_eq!(r.code, 2, "{}", r.stdout);
    assert_eq!(r.count("cli/a-plan-with-no-demand"), 1, "{}", r.stderr);
}

#[test]
fn a_demand_that_carries_a_volume_is_refused() {
    let text = std::fs::read_to_string(repo().join("tests/trees/serving-plan/demand.json")).unwrap();
    let file = fresh("plan-volume").join("demand.json");
    std::fs::write(&file, text.replacen("\"volume\": \"the host's\"", "\"volume\": \"40 per second\"", 1)).unwrap();
    let r = plan(tree("serving-plan"), &["--demand", file.to_str().unwrap()]);
    assert_eq!(r.code, 1);
    assert_eq!(r.count("cli/a-demand-that-does-not-read"), 1, "{}", r.stderr);
}
