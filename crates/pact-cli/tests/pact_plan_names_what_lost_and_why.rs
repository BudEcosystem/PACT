//! `pact plan` names every way of serving it weighed and, for each that
//! lost, why (docs/101 §4.10 `instead-of`; plan §4.5). On
//! `tests/trees/serving-plan`: an engine that does not list what a package
//! requires, a promise a prediction already breaks, the research gate, and
//! the ranking itself each say so, and the draft's `decided.uses.instead-of`
//! holds every loser once, with why.
//!
//! Mutations, measured: dropping the loser lines from `instead-of` fails
//! `the_draft_sets_aside_every_loser_once`; checking promises against a
//! prediction's `high` (unknown for a floor) instead of its `low` fails
//! `a_promise_a_prediction_already_breaks_loses`; the requires filter
//! skipped (every engine composed) fails `an_engine_that_lacks_a_token_loses_naming_it`
//! (the loss is then the checker's, without the token named in `because`).

mod serving_support;

use serving_support::*;

const DEMAND: &str = "tests/trees/serving-plan/demand.json";
const TIGHT: &str = "tests/trees/serving-plan/demand-tight.json";

fn considered(v: &serde_json::Value) -> Vec<serde_json::Value> {
    v["considered"].as_array().unwrap().clone()
}

fn find<'a>(cs: &'a [serde_json::Value], package: &str, engine: &str, cluster: &str) -> &'a serde_json::Value {
    cs.iter()
        .find(|c| c["package"] == package && c["engine"] == engine && c["cluster"] == cluster)
        .unwrap_or_else(|| panic!("no candidate {package} on {engine} at '{cluster}'"))
}

#[test]
fn every_loss_says_why() {
    for demand in [DEMAND, TIGHT] {
        for prefer in ["cheapest", "fastest", "balanced"] {
            let v = plan(tree("serving-plan"), &["--demand", demand, "--prefer", prefer, "--json"]).json();
            let cs = considered(&v);
            assert_eq!(cs.iter().filter(|c| c["won"] == true).count(), 1, "one winner");
            for c in &cs {
                let because = c["because"].as_array().unwrap();
                assert!(!because.is_empty(), "{c}");
                if c["won"] == false {
                    assert!(!because[0].as_str().unwrap().starts_with("recommended"), "{c}");
                }
            }
        }
    }
}

#[test]
fn an_engine_that_lacks_a_token_loses_naming_it() {
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--json"]).json();
    let cs = considered(&v);
    let c = find(&cs, "two-pools@1", "engine-a", "");
    assert_eq!(c["rules"], serde_json::json!(["serving/an-engine-that-cannot"]));
    assert!(c["because"][0].as_str().unwrap().contains("'hand-off-protocol.kv'"), "{c}");
}

#[test]
fn a_promise_a_prediction_already_breaks_loses() {
    // `per-word-under: 10ms`: the floor on site B's small devices is 14ms,
    // and site A's measured figure is 21.4ms.
    let v = plan(tree("serving-plan"), &["--demand", TIGHT, "--json"]).json();
    let cs = considered(&v);
    let b = find(&cs, "one-pool@1", "engine-a", "site-b");
    assert!(b["because"][0].as_str().unwrap().starts_with("cannot keep `per-word-under: 10ms`: memory-bandwidth-bound@1"), "{b}");
    let a = find(&cs, "one-pool@1", "engine-a", "site-a");
    assert!(a["because"][0].as_str().unwrap().starts_with("cannot keep `per-word-under: 10ms`: measured-elsewhere@1"), "{a}");
    let won = &cs[v["chosen"].as_u64().unwrap() as usize];
    assert_eq!((won["package"].as_str(), won["engine"].as_str(), won["cluster"].as_str()), (Some("one-pool@1"), Some("engine-b"), Some("site-a")));
}

#[test]
fn a_ranked_loser_names_the_winner_and_the_figure_it_lost_on() {
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--prefer", "cheapest", "--json"]).json();
    let cs = considered(&v);
    let c = find(&cs, "one-pool@1", "engine-a", "site-a");
    assert_eq!(
        c["because"][0],
        "lost to one-pool@1 on engine-a, small-24g of site-b (tp 2): it costs 4 USD an hour at its floor against 1.6 USD"
    );
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--prefer", "fastest", "--json"]).json();
    let cs = considered(&v);
    let c = find(&cs, "one-pool@1", "engine-a", "site-b");
    assert_eq!(
        c["because"][0],
        "lost to one-pool@1 on engine-b, big-80g of site-a (tp 1): its predicted per-word low is 14ms by memory-bandwidth-bound@1 against 8.4ms by memory-bandwidth-bound@1"
    );
}

#[test]
fn the_draft_sets_aside_every_loser_once() {
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--json"]).json();
    let cs = considered(&v);
    let draft = v["draft"].as_str().unwrap();
    let doc = pact_doc::parse_yaml(draft, camino::Utf8Path::new("deployment.yaml")).unwrap().to_json();
    let instead = doc["decided"]["uses"]["instead-of"].as_array().expect("instead-of");
    assert_eq!(instead.len(), cs.len() - 1, "every loser, once:\n{draft}");
    let mut values: Vec<&str> = instead.iter().map(|a| a["value"].as_str().unwrap()).collect();
    values.sort();
    values.dedup();
    assert_eq!(values.len(), instead.len(), "no value twice");
    for (a, c) in instead.iter().zip(cs.iter().filter(|c| c["won"] == false)) {
        assert_eq!(a["because"], c["because"][0], "{a}");
    }
}
