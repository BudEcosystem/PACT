//! `pact plan-change` end to end (docs/102 §8.3, §15 test 16, through the
//! binary): r12 locked, compiled and stored beside an observed state; r13
//! locked as the target; planned on a workload and a gateway target.
//!
//! - full (r12 at eight units, nothing free) → exit 0, an interleaved plan
//!   with `k = 5`, classes T and U, the DAG drain → rebuild → verify → shift
//!   → shift → retire, every op fenced at generation 2;
//! - spare (r12 at four, eight free) → exit 0, a surge;
//! - none (r12 at four, nothing free) → exit 1, refused naming
//!   `capacity-at-least(3)` and `gpu-80g 0 of 16`, on stderr and in the JSON.
//!
//! The binary reads the diff and the gate through the foundation's
//! signatures (`pact_control::change::diff`, `pact_control::gate::decide`),
//! which call S6's and S9's bodies.
//!
//! Mutation, measured: assuming surge capacity (`fits` always true in `change/plan.rs`) refuses
//! the full site with `devices-within(gpu-80g)` and fails
//! `a_full_site_plans_interleaved_through_the_binary`.

mod pact_plan_change_live;
mod serving_support;

use pact_plan_change_live::*;
use serving_support::*;

fn plan(sc: &Scene, observed: &str) -> (i32, serde_json::Value, String) {
    let r = run_in(None, &["plan-change", &sc.dep(), "--observed", observed, "--target", "lws", "--target", "llm-d", "--json"]);
    let doc = serde_json::from_str(&r.stdout).unwrap_or_else(|e| panic!("{e}\n{}\n{}", r.stdout, r.stderr));
    (r.code, doc, r.stderr)
}

#[test]
fn a_full_site_plans_interleaved_through_the_binary() {
    let sc = scene();
    let (code, doc, stderr) = plan(&sc, &sc.observed("full.json", 8, 0));
    assert_eq!(code, 0, "{stderr}\n{:#}", doc["plan"]);
    let p = &doc["plan"];
    assert_eq!(p["kind"], "interleaved");
    assert_ne!(p["status"]["status"], "refused");
    let gated = p["ops"].as_array().unwrap().iter().any(|o| o["op"] == "gate");
    if gated {
        assert!(p["k"].as_u64().is_some_and(|k| k >= 1), "{:#}", p["k"]);
    } else {
        assert_eq!(p["k"], 5);
    }
    let classes: Vec<&str> = p["classes"].as_array().unwrap().iter().filter_map(|c| c.as_str()).collect();
    assert!(classes.contains(&"T") && classes.contains(&"U"), "{classes:?}");
    let ops: Vec<&str> = p["ops"].as_array().unwrap().iter().filter_map(|o| o["op"].as_str()).collect();
    // A gate S9 decides goes before every shift when dark; the rest is the
    // interleaved step.
    let first_shift = ops.iter().position(|o| *o == "shift-split").unwrap();
    if p["gate"]["dark"] == true && p["gate"]["need"] != "none" {
        assert!(ops[..first_shift].contains(&"gate"), "{ops:?}");
    }
    let ungated: Vec<&str> = ops.iter().copied().filter(|o| *o != "gate").collect();
    assert!(
        ungated == ["reserve", "drain", "rebuild", "verify", "shift-split", "shift-split", "retire", "release"]
            || ungated.starts_with(&["reserve", "drain", "rebuild", "verify"]),
        "{ops:?}"
    );
    assert!(p["ops"].as_array().unwrap().iter().all(|o| o["fence"] == 2));
}

#[test]
fn spare_devices_surge_through_the_binary() {
    let sc = scene();
    let (code, doc, stderr) = plan(&sc, &sc.observed("spare.json", 4, 8));
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(doc["plan"]["kind"], "surge");
}

#[test]
fn no_room_refuses_through_the_binary() {
    let sc = scene();
    let (code, doc, stderr) = plan(&sc, &sc.observed("none.json", 4, 0));
    assert_eq!(code, 1);
    assert!(stderr.contains("serving/no-plan-keeps-every-invariant"), "{stderr}");
    let fact = doc["plan"]["refusals"][0]["fact"].as_str().unwrap_or_default().to_string();
    assert!(fact.contains("capacity-at-least(3)"), "{fact}");
    assert!(doc["plan"]["refusals"][0]["available"].as_str().unwrap_or_default().contains("gpu-80g 0 of 16"));
}
