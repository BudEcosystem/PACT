//! `pact plan-change` moves the kept state a revision migrates where the
//! engines' records list `kv.export` and `kv.import`, and replays it where
//! they do not (docs/102 §8.4).
//!
//! Mutation, measured: planning from a diff given no engine facts (`change::diff`
//! in `plan_change.rs`) replays it in both and fails this.

mod serving_support;

use serving_support::*;

const ENGINE: &str = "engines/token-engine-b.yaml";
const VERB: &str = "    call: {shape: http, method: POST, path: /kv}\n    needs-first: [equal-fingerprint]\n    \
if-pre-empted: abort-safe\n    on-lease-expiry: resume\n    reversible: yes\n";

fn how(listed: bool) -> String {
    let root = fresh("plan-change-migrates");
    copy_tree(&example(), &root);
    copy_tree(&tree("serving-observed"), &root);
    if listed {
        let file = root.join(ENGINE);
        let text = std::fs::read_to_string(&file).unwrap();
        let source = "    source: \"the engine's manual (illustrative)\"\n";
        let verbs = format!("verbs:\n  kv.export:\n{source}{VERB}  kv.import:\n{source}{VERB}");
        std::fs::write(&file, text.replacen("verbs:\n", &verbs, 1)).unwrap();
    }
    let folder = root.join("deployments/observed");
    let folder_s = folder.to_string_lossy().into_owned();
    let ok = |args: &[&str]| {
        let r = run_in(None, args);
        assert_eq!(r.code, 0, "{args:?}\n{}\n{}", r.stdout, r.stderr);
        r
    };
    ok(&["check", "--lock", &folder_s]);
    let compiled = ok(&["compile", &folder_s]).json();
    let lock = compiled["revision"]["lock"].as_str().unwrap().to_string();
    let short = lock.trim_start_matches("sha256:")[..12].to_string();
    let units: Vec<serde_json::Value> = compiled["pools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| serde_json::json!({"unit": p["unit"]["id"], "pool": p["name"], "revision": short, "generation": 1, "replicas": 2, "ready": 2, "restarts": 0}))
        .collect();
    let observed = serde_json::json!({
        "observed-version": 1,
        "deployment": "observed",
        "taken-at": 100,
        "generation-seen": 1,
        "control-plane": {"schema": "pact.dev/v1", "walker-ir": "2", "reconciler": "1"},
        "time-sync": true,
        "units": units,
        "running": [{"spec": compiled["revision"]["spec"], "lock": lock, "short": short, "compiled": compiled}],
        "capacity": {"gpu-80g": {"free": 32, "total": 64}},
    });
    let at = fresh("plan-change-migrates-observed").join("observed.json");
    std::fs::write(&at, observed.to_string()).unwrap();
    let file = folder.join("deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("writers: {at-least: 2,", "writers: {at-least: 3,", 1)).unwrap();
    ok(&["check", "--lock", &folder_s]);
    let r = run_in(None, &["plan-change", &folder_s, "--observed", &at.to_string_lossy(), "--target", "lws", "--json"]);
    r.json()["diff"]["migrations"][0]["how"].as_str().unwrap_or_else(|| panic!("{}\n{}", r.stdout, r.stderr)).to_string()
}

#[test]
fn kept_state_moves_only_where_both_engines_list_the_verbs() {
    assert_eq!(how(true), "move");
    assert_eq!(how(false), "replay");
}
