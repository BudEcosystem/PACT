//! Doc 101 acceptance test 13: `pact demand --against <deployment>` holds
//! a kept cache's `forgets.after` to the trace's **p95** gap between turns,
//! never the mean (docs/101 §5.1).
//!
//! The fixture trace (`tests/trees/serving-demand/refund-desk-run.json`):
//! mean gap 15.025s, p95 45s, largest 48s. Against `chat-b-pd`, whose
//! conversation cache forgets after 60s, it holds; an edited copy at 30s is
//! reported cold — and the mean, 15s, would have said it holds. At 46s it
//! holds on the p95 and would be cold on the largest gap.
//!
//! Mutation, measured: comparing `forgets.after` with the median gap (10s;
//! the mean, 15.025s, is below 30s too) in `cache::compare` reports the 30s
//! copy as holding and fails `a_cache_shorter_than_the_p95_gap_is_reported_cold`;
//! comparing with the largest gap reports the 46s copy cold and fails
//! `a_cache_between_the_p95_and_the_largest_gap_holds`.

mod serving_support;

use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

fn against(deployment: &str) -> serde_json::Value {
    run_json(&["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", deployment])
}

fn conversations(json: &serde_json::Value) -> serde_json::Value {
    let cache = json["demands"][0]["cache"].as_array().expect("a cache comparison").clone();
    cache.into_iter().find(|c| c["keep"] == "conversations").expect("the readers read 'conversations'")
}

fn edited(after: &str) -> String {
    let dir = edited_example(&[("deployments/chat-b-pd/deployment.yaml", "forgets: {after: 60s}", &format!("forgets: {{after: {after}}}"))]);
    format!("{dir}/deployments/chat-b-pd")
}

#[test]
fn a_cache_that_outlasts_the_p95_gap_holds() {
    let json = against("examples/serving/deployments/chat-b-pd");
    let c = conversations(&json);
    assert_eq!((c["forgets-after"].as_str(), c["gap-p95"].as_str(), c["holds"].as_bool()), (Some("60s"), Some("45s"), Some(true)), "{c}");
    assert!(c["says"].as_str().unwrap().contains("step k+1 re-reads step k's cache"));
    assert_eq!(json["demands"][0]["gap-mean-seconds"], 15.025);
}

#[test]
fn a_cache_shorter_than_the_p95_gap_is_reported_cold() {
    let json = against(&edited("30s"));
    let c = conversations(&json);
    assert_eq!(c["holds"], false, "{c}");
    let says = c["says"].as_str().unwrap();
    assert!(says.starts_with("cold:") && says.contains("serves every step cold"), "{says}");
    assert!(json["demands"][0]["gap-mean-seconds"].as_f64().unwrap() < 30.0, "the mean alone would have said it holds");

    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", &edited("30s")]);
    assert_eq!(r.code, 0, "a report, not a refusal: {}", r.stderr);
    assert!(r.stdout.contains("cache         conversations — cold:"), "{}", r.stdout);
    assert!(r.stdout.contains("p95 45s") && r.stdout.contains("the mean is 15.025s"), "{}", r.stdout);
}

#[test]
fn a_cache_between_the_p95_and_the_largest_gap_holds() {
    let c = conversations(&against(&edited("46s")));
    assert_eq!(c["holds"], true, "{c}");
}

/// A stale lock refuses the comparison, as it refuses `pact compile`.
///
/// Mutation, measured: exiting 0 after `compile_one`'s refusal fails this.
#[test]
fn a_stale_lock_refuses_the_comparison() {
    let dir = edited_example(&[]);
    let deployment = format!("{dir}/deployments/chat-b-pd");
    let lock = run_in(None, &["check", "--lock", &deployment]);
    assert_eq!(lock.code, 0, "{}{}", lock.stdout, lock.stderr);
    let file = format!("{deployment}/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("forgets: {after: 60s}", "forgets: {after: 30s}", 1)).unwrap();
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", &deployment]);
    assert_eq!(r.code, 1, "{}{}", r.stdout, r.stderr);
    assert!(r.stdout.is_empty());
    assert!(r.told.iter().any(|(_, rule)| rule == "serving/a-stale-lock"), "{:?}", r.told);
}
