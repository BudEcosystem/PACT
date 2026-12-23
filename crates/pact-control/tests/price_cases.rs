//! `tests/conformance/prices.json`, the bills every port answers alike, asked of
//! [`pact_control::figures::bill::bill`]; and what a traced run costs, which is
//! this port's alone.
//!
//! Mutations, measured, each failing the case that names it: letting a quantity
//! nobody priced through; billing only the tokens past a tier's length; reading
//! a silent cache as one that served nothing priced; leaving out the check that
//! a priced quantity was counted.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use pact_control::demand::trace::{TraceRun, TraceStep};
use pact_control::figures::bill::{Bill, Costs, Counted, bill, traced};
use pact_doc::Node;
use serde_json::Value;
use support::*;

fn node(v: &Value) -> Option<Node> {
    (!v.is_null()).then(|| pact_doc::parse_yaml(&v.to_string(), "a case".into()).expect("JSON reads as YAML"))
}

fn order() -> Vec<String> {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).expect("spec/schema.yaml");
    let mut diags = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut diags);
    pact_loader::serving::quantities(&schema)
}

fn counted(v: &Value) -> Counted {
    Counted {
        prompt: v["prompt"].as_u64().unwrap(),
        completion: v["completion"].as_u64().unwrap(),
        cache_read: v["cache-read"].as_u64(),
        cache_write: v["cache-write"].as_u64(),
        quantities: v["quantities"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, n)| (k.clone(), n.as_f64().unwrap()))
            .collect::<BTreeMap<_, _>>(),
        counts: v["counts"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect::<BTreeSet<_>>(),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

#[test]
fn every_shared_bill_is_the_same_here() {
    let text = std::fs::read_to_string(repo().join("tests/conformance/prices.json")).expect("prices.json");
    let held: Value = serde_json::from_str(&text).expect("prices.json reads");
    let order = order();
    let mut wrong = Vec::new();
    let mut asked = 0;
    for c in held["cases"].as_array().unwrap().iter().filter(|c| c["decider"] == "bill") {
        asked += 1;
        let said = bill(node(&c["case"]["cost"]).as_ref(), &counted(&c["case"]["counted"]), &order);
        let expect = &c["expect"];
        let same = match &said {
            Bill::Priced { money, currency } => {
                expect["money"].as_f64().is_some_and(|m| close(m, *money)) && expect["currency"] == currency.as_str()
            }
            Bill::Unpriced { reason } => expect["unpriced"] == reason.as_str(),
        };
        if !same {
            wrong.push(format!("{}: {said:?}, not {expect}", c["name"]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(asked > 40, "{asked} cases asked");
}

fn step(step: u32, prompt: u64, completion: u64) -> TraceStep {
    TraceStep { step, prompt_tokens: prompt, completion_tokens: completion, prefix_tokens: Some(prompt / 2), ..TraceStep::default() }
}

fn run(case: &str, steps: Vec<TraceStep>) -> TraceRun {
    TraceRun { case: case.into(), agent: "a".into(), steps }
}

fn cost(yaml: &str) -> Node {
    pact_doc::parse_yaml(yaml, "a cost".into()).expect("a cost reads")
}

/// Each step is a call, so a tier is reached by one prompt and never by a run's
/// sum. A trace's prefix is not a cache's bill: every prompt token is input.
#[test]
fn a_traced_run_is_billed_call_by_call() {
    let row = cost(
        "{input-per-mtok: 1 USD, output-per-mtok: 2 USD, cache-read-per-mtok: 0.1 USD, \
         long-prompt: {above-tokens: 1500, input-per-mtok: 10 USD, output-per-mtok: 20 USD}}",
    );
    let runs = [
        run("01", vec![step(1, 1000, 100), step(2, 1000, 100)]),
        run("02", vec![step(1, 2000, 100)]),
        run("03", vec![step(1, 500, 0)]),
        run("04", Vec::new()),
    ];
    let Costs::Known { typical, most, currency } = traced(Some(&row), runs.iter(), &order()) else {
        panic!("every step is priced");
    };
    assert!(close(typical, 0.0024), "the median run, 2 x (1000 in + 100 out): {typical}");
    assert!(close(most, 0.022), "the long prompt, wholly at its tier: {most}");
    assert_eq!(currency, "USD");
}

#[test]
fn one_step_nobody_can_price_leaves_the_runs_unknown() {
    let row = cost("{input-per-mtok: 1 USD, output-per-mtok: 2 USD, per: {images: 0.003 USD}}");
    let drew = |n: u64| TraceStep { images: Some(n), ..step(1, 1000, 0) };
    let plain = || step(2, 1000, 0);
    let priced = traced(Some(&row), [run("01", vec![drew(2), plain()])].iter(), &order());
    assert!(matches!(priced, Costs::Known { most, .. } if close(most, 0.008)), "a step without pictures: {priced:?}");
    let runs = [run("02", vec![step(1, 1000, 0)])];
    assert_eq!(
        traced(Some(&row), runs.iter(), &order()),
        Costs::Unknown { reason: "step 1 of case '02': the row prices `images`, which is not counted".into() }
    );
    assert_eq!(traced(Some(&row), [].iter(), &order()), Costs::Unknown { reason: "no run was traced".into() });
}
