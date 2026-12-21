//! Prompt tokens are billed once per request (docs/102 §6.8 per-edge
//! composition, §15 test 23).
//!
//! A route of several steps says on each what it counts towards what the
//! caller pays (`bills: prompt | completion | all | none`). The prompt is
//! read once; two steps that each bill it charge the caller twice for one
//! prompt. `pact walk` counts the steps that bill the prompt (`prompt` or
//! `all`) and refuses more than one, under `serving/prompt-billed-twice`.
//!
//! The fixture is `tests/trees/serving-routes`' `fork-a`: three works on one
//! pool, two steps.
//!
//! Mutation, measured: billing per hop with no limit (dropping the refusal
//! in `plan_with`) fails `two_steps_billing_the_prompt_are_refused`;
//! counting `all` as no prompt fails `all_bills_the_prompt_too`.

mod serving_support;

use serving_support::*;

const RULE: &str = "serving/prompt-billed-twice";
const FILE: &str = "deployments/fork-a/deployment.yaml";
const FIRST: &str = "{from: read-input, to: attempt, ";
const SECOND: &str = "{from: attempt, to: combine, ";

fn walk(path: &str) -> Run {
    assert_clean(&check_with(&["--deny-warnings"], path));
    run_in(None, &["walk", &format!("{path}/deployments/fork-a"), "--json"])
}

#[test]
fn the_prompt_billed_on_one_step_is_billed_once() {
    let path = edited_all(
        "serving-routes",
        &[(FILE, FIRST, "{from: read-input, to: attempt, bills: prompt, "), (FILE, SECOND, "{from: attempt, to: combine, bills: completion, ")],
    );
    let r = walk(&path);
    assert!(r.ok(), "{}", r.stderr);
    let plan = r.json();
    assert_eq!(plan["billing"], serde_json::json!({"completion": 1, "prompt": 1}));
}

#[test]
fn two_steps_billing_the_prompt_are_refused() {
    let path = edited_all(
        "serving-routes",
        &[(FILE, FIRST, "{from: read-input, to: attempt, bills: prompt, "), (FILE, SECOND, "{from: attempt, to: combine, bills: prompt, ")],
    );
    let r = walk(&path);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
    assert_eq!(r.json()["billing"]["prompt"], 2);
}

#[test]
fn all_bills_the_prompt_too() {
    let path = edited_all(
        "serving-routes",
        &[(FILE, FIRST, "{from: read-input, to: attempt, bills: prompt, "), (FILE, SECOND, "{from: attempt, to: combine, bills: all, ")],
    );
    let r = walk(&path);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
}
