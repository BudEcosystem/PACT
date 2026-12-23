//! docs/102 §10 "load outside the envelope": a revision says the load it
//! was planned for (`revision.planned-for`); a measurement driven at more
//! requests at once, or an expected load that arrives faster, holds more at
//! once or sends larger requests, is reported as a note — never refused, so
//! the deployment still serves. On `tests/trees/serving-figures` (chat-b-pd
//! measured with sixteen in flight, expecting 20 a second and prompts of
//! up to 32000 tokens); every figure is illustrative.
//!
//! Mutation, measured: reporting it as an error fails the two tests whose
//! load is outside;
//! comparing the measurement's concurrency with the arrival rate (not with
//! `at-once`) fails `a_measurement_driven_past_the_envelope_is_noted`.

mod serving_support;

use serving_support::*;

const FILE: &str = "deployments/chat-b-pd/deployment.yaml";
const RULE: &str = "serving/a-load-outside-the-envelope";

fn planned(load: &str) -> Outcome {
    let dst = fresh("envelope");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-figures"), &dst);
    let p = dst.join(FILE);
    let text = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, text.replacen("promises:\n", &format!("revision:\n  planned-for:\n{load}promises:\n"), 1)).unwrap();
    check(&dst)
}

fn noted_only(out: &Outcome, times: usize) {
    assert!(out.ok, "a load outside the envelope never refuses:\n{}", out.stdout);
    assert_eq!(out.count(RULE), times, "{}", out.stdout);
    assert_eq!(out.severity_of(RULE), Some("note"), "{}", out.stdout);
}

#[test]
fn a_measurement_driven_past_the_envelope_is_noted() {
    let out = planned("    arrivals: {per-second: 40, at-once: 8}\n");
    noted_only(&out, 1);
    assert!(out.stdout.contains("driven at 16 requests at once"), "{}", out.stdout);
}

#[test]
fn a_load_that_arrives_faster_or_sends_more_is_noted() {
    let out = planned(
        "    arrivals: {per-second: 10, at-once: 32}\n    requests:\n      - share: 1\n        in: {text-tokens: {typical: 2000, at-most: 8000}}\n        out: {text-tokens: {typical: 300, at-most: 2000}}\n",
    );
    noted_only(&out, 2);
}

#[test]
fn a_load_inside_the_envelope_says_nothing() {
    let out = planned("    arrivals: {per-second: 40, at-once: 32}\n");
    assert_clean(&out);
}
