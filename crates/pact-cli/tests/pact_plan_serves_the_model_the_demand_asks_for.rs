//! `pact plan` recommends an arrangement of the model the demand names, for
//! what the demand needs of it: another kind of model's package loses, a
//! need the records say is not met loses, one they say nothing of is said,
//! and a model is split on whatever the engine calls the axis that splits it.

mod serving_support;
use serving_support::*;

use serde_json::Value;

const ENGINES: [&str; 2] = ["engines/engine-a.yaml", "engines/engine-b.yaml"];

/// `pact plan` of the fixture with `changes`, its demand changed by `ask`.
fn planned(changes: &[(&str, &str, &str)], ask: &dyn Fn(&mut Value), args: &[&str]) -> (Run, Value) {
    let root = edited_all("serving-plan", changes);
    let mut demand: Value = serde_json::from_str(&std::fs::read_to_string(tree("serving-plan").join("demand.json")).unwrap()).unwrap();
    ask(&mut demand["demands"][0]);
    let file = fresh("demand").join("demand.json");
    std::fs::write(&file, demand.to_string()).unwrap();
    let file = file.to_string_lossy().into_owned();
    let mut all = vec!["--demand", file.as_str(), "--json"];
    all.extend(args);
    let r = plan(&root, &all);
    let v = serde_json::from_str(&r.stdout).unwrap_or(Value::Null);
    (r, v)
}

fn losing(v: &Value, rule: &str) -> Vec<Value> {
    v["considered"].as_array().into_iter().flatten().filter(|c| c["rules"].to_string().contains(rule)).cloned().collect()
}

fn won(v: &Value) -> bool {
    v["considered"].as_array().into_iter().flatten().any(|c| c["won"] == true)
}

/// The fixture's packages name no `api:`: what they run says it, and where
/// one names its calls, those do.
///
/// Mutations, measured: `another_kind` answering nothing recommends a chat
/// pool for an embedding model; not reading `never-runs:` does too.
#[test]
fn an_arrangement_for_another_kind_of_model_loses() {
    let (_, v) = planned(&[("catalog.yaml", "kind: language", "kind: embedding")], &|_| {}, &[]);
    assert!(!won(&v), "{v:#}");
    let lost = losing(&v, "plan/an-arrangement-for-another-kind-of-model");
    assert!(lost.iter().any(|c| c["because"].to_string().contains("runs decode work")), "{v:#}");

    let demand = fresh("demand").join("demand.json");
    let text = std::fs::read_to_string(tree("serving-plan").join("demand.json")).unwrap();
    std::fs::write(&demand, text.replace("chat-model-x", "rank-model-a")).unwrap();
    let v = plan(example(), &["--demand", &demand.to_string_lossy(), "--json"]).json();
    assert!(!won(&v), "{v:#}");
    let lost = losing(&v, "plan/an-arrangement-for-another-kind-of-model");
    assert!(lost.iter().any(|c| c["because"].to_string().contains("answers chat calls")), "{v:#}");
}

/// Mutations, measured: `missed` answering nothing recommends past the need;
/// `unsaid` answering nothing leaves the winner silent of it.
#[test]
fn a_need_of_the_demand_is_met_missed_or_said() {
    let calls = |d: &mut Value| d["requirements"] = serde_json::json!({"tool-calling": "yes"});
    // No engine of the fixture reads a tool call.
    let (_, v) = planned(&[], &calls, &[]);
    assert!(!won(&v), "{v:#}");
    let lost = losing(&v, "plan/a-need-of-the-demand-not-met");
    assert!(lost.iter().all(|c| c["because"].to_string().contains("lists no reader of tool calls")), "{lost:#?}");
    // One that does is recommended, and the draft turns the reader on.
    let reads = "\nparsers:\n  tool-calls:\n    json-calls: {source: \"the engine's manual, readers (illustrative)\"}\nmetrics:\n";
    let with: Vec<(&str, &str, &str)> = ENGINES.iter().map(|e| (*e, "\nmetrics:\n", reads)).collect();
    let (r, v) = planned(&with, &calls, &[]);
    assert!(won(&v), "{}\n{v:#}", r.stderr);
    assert!(r.stdout.contains("tool-calls: json-calls"), "{}", r.stdout);
    // Where the demand has its data stay, no site says it is.
    let (_, v) = planned(&[], &|d| d["residency"] = serde_json::json!("eu"), &[]);
    let said = v.to_string();
    assert!(said.contains("data-stays-in: eu"), "{v:#}");
}

/// Mutation, measured: `axis` answering `tp` for every engine fails this.
#[test]
fn a_model_is_split_on_the_axis_the_engine_names() {
    let (_, plain) = planned(&[], &|_| {}, &["--prefer", "cheapest"]);
    let mut changes: Vec<(&str, &str, &str)> = Vec::new();
    for e in ENGINES {
        changes.push((e, "\n  tp:\n", "\n  shard:\n"));
    }
    for f in [
        "deployments/chat-x-a/deployment.yaml",
        "packages/one-pool/1/fixtures/alone/deployment.yaml",
        "packages/far-split/1/fixtures/alone/deployment.yaml",
        "packages/two-pools/1/fixtures/apart/deployment.yaml",
        "packages/two-pools/1/fixtures/apart/deployment.yaml",
    ] {
        changes.push((f, "{tp:", "{shard:"));
    }
    let (r, v) = planned(&changes, &|_| {}, &["--prefer", "cheapest"]);
    assert!(won(&v), "{}\n{v:#}", r.stderr);
    let of = |v: &Value| v["considered"][v["chosen"].as_u64().unwrap() as usize].clone();
    for k in ["package", "engine", "cluster", "class"] {
        assert_eq!(of(&plain)[k], of(&v)[k], "{k}");
    }
    assert_eq!(of(&v)["layout"], serde_json::json!({"shard": 2}), "{:#}", of(&v));
    // An engine that lists no such axis is tried on one device alone.
    let gathers: Vec<(&str, &str, &str)> = ENGINES.iter().map(|e| (*e, "collective: all-reduce", "collective: send-recv")).collect();
    let (_, v) = planned(&gathers, &|_| {}, &["--prefer", "cheapest"]);
    assert!(v.to_string().contains("lists no axis that splits a model across several"), "{v:#}");
}
