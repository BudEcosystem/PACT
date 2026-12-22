//! `pact demand --traces T --against <catalogue>` says what a traced run costs
//! on the row it is bound against, in the row's own units (docs/101 §10, price
//! 11). It is a report: nothing is refused for it, and a run that cannot be
//! priced says why and is never 0.
//!
//! Mutations, measured: billing `prefix-tokens` as cache reads fails
//! `every_prompt_token_is_billed_as_input`; answering 0 for an unpriced run
//! fails `a_run_nobody_can_price_says_why`; leaving `costs` out of the JSON
//! fails every test here.

mod serving_support;

use serde_json::{Value, json};
use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

fn args<'a>(more: &[&'a str]) -> Vec<&'a str> {
    let mut all = vec!["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", "examples/serving"];
    all.extend_from_slice(more);
    all
}

fn costs_on(row: &str) -> Value {
    run_json(&args(&["--model", row]))["demands"][0]["costs"].clone()
}

/// The cost of each run of the trace, dearest last, by `of` over its steps.
fn runs_by_hand(of: impl Fn(&Value) -> f64) -> Vec<f64> {
    let text = std::fs::read_to_string(repo().join(TRACE)).unwrap();
    let trace: Value = serde_json::from_str(&text).unwrap();
    let mut runs: Vec<f64> =
        trace["runs"].as_array().unwrap().iter().map(|r| r["steps"].as_array().unwrap().iter().map(&of).sum()).collect();
    runs.sort_by(f64::total_cmp);
    runs
}

fn is(said: &Value, by_hand: &[f64]) {
    for (word, wanted) in [("typical", by_hand[(by_hand.len() - 1) / 2]), ("most", by_hand[by_hand.len() - 1])] {
        let got = said[word].as_f64().unwrap_or_else(|| panic!("{word}: {said}"));
        assert!((got - wanted).abs() <= 1e-9 * wanted, "{word}: {got}, not {wanted}");
    }
    assert_eq!(said["currency"], "USD");
}

/// chat-model-b prices cache reads, and the trace says most of each prompt
/// repeats the last: a repeat is not a cache's bill, so none is taken off.
#[test]
fn every_prompt_token_is_billed_as_input() {
    let by_hand = runs_by_hand(|s| s["prompt-tokens"].as_f64().unwrap() * 0.40e-6 + s["completion-tokens"].as_f64().unwrap() * 1.20e-6);
    is(&costs_on("chat-model-b"), &by_hand);
    let text = run_in(None, &args(&["--model", "chat-model-b"]));
    assert_eq!(text.code, 0, "{}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().filter(|l| l.trim_start().starts_with("costs")).collect();
    assert_eq!(lines.len(), 1, "{}", text.stdout);
    assert!(lines[0].contains("typical 0.0206984 USD, at most 0.0454256 USD"), "{}", lines[0]);
    assert!(lines[0].contains("every prompt token at the input price"), "{}", lines[0]);
}

#[test]
fn a_row_priced_per_picture_is_billed_in_pictures() {
    is(&costs_on("picture-model-a"), &runs_by_hand(|s| s["images"].as_f64().unwrap_or(0.0) * 0.003));
}

#[test]
fn a_run_nobody_can_price_says_why() {
    for (row, why) in [
        ("chat-model-a", "step 1 of case '01-clear-approve': the row writes no price"),
        ("listen-model-a", "step 1 of case '01-clear-approve': the row prices `audio-seconds`, which is not counted"),
        ("no-such-row", "the catalogue has no row 'no-such-row'"),
    ] {
        assert_eq!(costs_on(row), json!({"unknown": why}), "{row}");
    }
    let unnamed = run_json(&args(&[]));
    assert_eq!(unnamed["demands"][0]["costs"], json!({"unknown": "the agent names no model; name a row with `--model`"}));
    let all = run_json(&["demand", "examples/refund-desk", "--traces", TRACE, "--against", "examples/serving", "--model", "chat-model-b"]);
    assert_eq!(all["demands"][0]["costs"], json!({"unknown": "the trace has no run of 'fraud-checker'"}));
}

/// With no trace there is no run, and a deployment is not a row: neither says
/// anything of a cost.
#[test]
fn only_a_traced_run_on_a_catalogues_row_has_a_cost() {
    let no_trace = run_json(&["demand", "examples/refund-desk", "--against", "examples/serving", "--model", "chat-model-b"]);
    let a_deployment = run_json(&["demand", "examples/refund-desk", "--traces", TRACE, "--against", "examples/serving/deployments/chat-b-pd"]);
    for v in [no_trace, a_deployment] {
        for d in v["demands"].as_array().unwrap() {
            assert!(d.get("costs").is_none(), "{d}");
        }
    }
}
