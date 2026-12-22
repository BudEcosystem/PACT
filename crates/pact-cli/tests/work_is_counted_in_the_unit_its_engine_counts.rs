//! A work is counted in the unit its engine counts that kind of work in
//! (docs/101 §4.2, §4.12a: `serving/work-counted-in-another-unit`).
//!
//! The hole: a deployment says `counted-in:` of a work and an engine record
//! says it of a kind of work, and nothing compared the two. Measured before
//! the rule: every engine record of `examples/serving` changed from `tokens`
//! to `characters`, and `pact check` stayed clean.
//!
//! Mutation, measured: `load::counted_otherwise` returning at the top fails
//! both tests that refuse.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-families";
const DEPLOYMENT: &str = "deployments/image-a/deployment.yaml";
const ENGINE: &str = "engines/picture-engine.yaml";
const RULE: &str = "serving/work-counted-in-another-unit";

/// Mutation of the deployment: `draw` counted in items on an engine that
/// counts it in steps.
#[test]
fn a_work_counted_in_another_unit_than_its_engine_is_refused() {
    let out = check(edited(TREE, DEPLOYMENT, "{kind: draw, counted-in: steps,", "{kind: draw, counted-in: items,"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("counted-in: steps"), "{}", out.stdout);
}

/// Mutation of the record: the engine counts drawing in characters.
#[test]
fn a_record_that_counts_the_work_otherwise_refuses_the_deployment() {
    let out = check(edited(TREE, ENGINE, "counted-in: steps", "counted-in: characters"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("counted-in: characters"), "{}", out.stdout);
}

/// Left out of either, there is nothing to compare.
#[test]
fn a_unit_nobody_wrote_is_not_compared() {
    for (file, written) in [(DEPLOYMENT, "counted-in: steps, "), (ENGINE, "    counted-in: steps\n")] {
        let out = check(edited(TREE, file, written, ""));
        assert_eq!(out.count(RULE), 0, "{file}: {}", out.stdout);
        assert!(out.ok, "{file}: {}", out.stdout);
    }
}
