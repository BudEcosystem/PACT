//! When nothing fits, `pact plan` recommends nothing and names every loss
//! (plan §4.5, §5 "nothing fits"). On `tests/trees/serving-plan`, for
//! `chat-model-huge` (1600 GB of weights): no unit of either site holds it
//! at any layout its machines allow, so every candidate is lost — to the
//! memory fit at the largest layout tried, to an engine that lacks a token,
//! or to the research gate — and the command exits 1 with no draft and
//! writes nothing, even with `--to`.
//!
//! Mutations, measured: stopping at the first layout (tp 1) fails
//! `every_loss_is_named_and_nothing_is_drafted` (the layout tried is then
//! not the machine's largest); writing an empty draft when nothing won
//! fails it too (`draft` is not null).

mod serving_support;

use serving_support::*;

const DEMAND: &str = "tests/trees/serving-plan/demand.json";

#[test]
fn every_loss_is_named_and_nothing_is_drafted() {
    let dst = fresh("plan-nothing");
    let to = dst.join("deployments/huge");
    let r = plan(tree("serving-plan"), &["--demand", DEMAND, "--model", "chat-model-huge", "--to", &to.to_string_lossy(), "--json"]);
    assert_eq!(r.code, 1, "nothing fits: {}", r.stderr);
    let v = r.json();
    assert!(v["chosen"].is_null(), "{v}");
    assert!(v["draft"].is_null(), "{v}");
    assert_eq!(v["binds"], false);
    assert!(!to.exists(), "nothing is written when nothing is recommended");
    let cs = v["considered"].as_array().unwrap();
    assert_eq!(cs.len(), 11, "every package × engine × cluster × class weighed");
    let mut fit = 0;
    for c in cs {
        assert_eq!(c["won"], false);
        let because: Vec<&str> = c["because"].as_array().unwrap().iter().map(|b| b.as_str().unwrap()).collect();
        assert!(!because.is_empty(), "{c}");
        if c["rules"].as_array().unwrap().iter().any(|r| r == "loader/a-unit-that-cannot-hold-its-model") {
            fit += 1;
            let per_node = if c["class"] == "big-80g" { 8 } else { 4 };
            assert_eq!(c["layout"]["tp"], per_node, "the largest layout its machines hold was tried: {c}");
            assert!(because.iter().any(|b| b.starts_with("does not fit on ")), "{c}");
        }
    }
    assert_eq!(fit, 10, "every composed candidate is lost to the fit");
}

#[test]
fn the_text_says_nothing_is_recommended_and_lists_each_loss() {
    let r = plan(tree("serving-plan"), &["--demand", DEMAND, "--model", "chat-model-huge"]);
    assert_eq!(r.code, 1);
    assert!(r.stdout.contains("Nothing is recommended"), "{}", r.stdout);
    assert_eq!(r.stdout.matches("\n  lost  ").count(), 11, "{}", r.stdout);
    assert!(!r.stdout.contains("\n  won "), "{}", r.stdout);
    assert!(!r.stdout.contains("The draft"), "{}", r.stdout);
}
