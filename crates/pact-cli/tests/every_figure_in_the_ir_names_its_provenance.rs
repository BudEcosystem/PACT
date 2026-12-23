//! docs/102 §7.3 "Costs" (plan §4.2, D4): every node and hyperedge of
//! `pact ir` carries a demand vector, and every figure in it names its
//! provenance — `measured` (with its harness, sample size **and the
//! statistic it holds for**), `recorded` (with its source), or `unknown`
//! (with why). The builder never predicts: no figure in an IR is
//! `predicted`. A pool's money per hour and power are its device class's
//! price and power at its floor of members; the route's latency is the
//! measurement read at the deployment's typical input.
//!
//! Fixtures: `tests/trees/serving-ir-agent` (with its desk) and
//! `examples/serving`'s `chat-a` (no workspace).
//!
//! Owner: slice S2 of phases 5-6. Drives `pact ir` (slice S1's command and
//! its pool and route nodes): passes after integration. Mutations measured
//! on the builder (`build::costs`'s unit tests): dropping the measurement's
//! statistic, a default that fills `predicted`, or pricing a pool at one
//! device whatever its floor, fails this.

mod serving_support;

use serving_support::{ir, repo};

/// Every figure of `out`: `(owner id, term, figure)`.
fn figures(out: &serde_json::Value) -> Vec<(String, String, serde_json::Value)> {
    let mut all = Vec::new();
    for list in ["nodes", "hyperedges"] {
        for item in out[list].as_array().unwrap() {
            let id = item["id"].as_str().unwrap().to_string();
            let d = &item["demand"];
            for term in ["compute", "money-per-hour", "energy"] {
                assert!(!d[term].is_null(), "{id} has no {term}");
                all.push((id.clone(), term.to_string(), d[term].clone()));
            }
            for map in ["memory", "bandwidth", "latency"] {
                for (k, f) in d[map].as_object().unwrap() {
                    all.push((id.clone(), format!("{map}.{k}"), f.clone()));
                }
            }
        }
    }
    all
}

fn every_figure_names_its_provenance(out: &serde_json::Value) {
    for (id, term, f) in figures(out) {
        let p = &f["provenance"];
        match p["kind"].as_str().unwrap() {
            "measured" => {
                for k in ["source", "harness", "sample-size", "statistic"] {
                    assert!(!p[k].is_null(), "{id} {term}: a measured figure names its {k}");
                }
            }
            "recorded" => assert!(p["source"].as_str().is_some_and(|s| !s.is_empty()), "{id} {term}"),
            "unknown" => assert!(f["value"].is_null() && p["why"].as_str().is_some_and(|s| !s.is_empty()), "{id} {term}"),
            "calibrated" => assert!(p["record"].is_string()),
            other => panic!("{id} {term}: the builder never makes a {other} figure"),
        }
    }
}

#[test]
fn every_figure_of_the_desks_deployment_names_its_provenance() {
    let tree = repo().join("tests/trees/serving-ir-agent");
    let out = ir(
        tree.join("deployments/tries-a"),
        &["--workspace", &tree.join("desk").to_string_lossy(), "--traces", &tree.join("desk-run.json").to_string_lossy(), "--json"],
    )
    .json();
    every_figure_names_its_provenance(&out);
    let node = |id: &str| out["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap_or_else(|| panic!("no {id}")).clone();
    let latency = &node("tries-a#route")["demand"]["latency"]["first-reply-within"];
    assert_eq!(latency["provenance"]["kind"], "measured");
    assert_eq!(latency["provenance"]["statistic"], "p95", "a measured latency keeps its statistic");
    assert_eq!(latency["provenance"]["sample-size"], 200);
    let money = &node("tries-a#pool/writers")["demand"]["money-per-hour"];
    assert_eq!((money["value"].as_f64(), money["provenance"]["kind"].as_str()), (Some(5.0), Some("recorded")));
    let call = &node("desk@ws#call/solver/text-model-a")["demand"]["latency"]["first-reply-within"];
    assert_eq!(call, latency, "a call the route realises has the route's measured latency");
}

#[test]
fn every_figure_of_a_worked_deployment_names_its_provenance() {
    let out = ir(repo().join("examples/serving/deployments/chat-a"), &["--json"]).json();
    every_figure_names_its_provenance(&out);
    assert!(figures(&out).iter().any(|(_, _, f)| f["provenance"]["kind"] == "measured"), "measurements/chat-a.yaml is read");
}
