//! **A package never writes answers, costs or bound-at** (docs/102 §5.1,
//! acceptance test 9).
//!
//! A package is used on hardware it was never run on. So three things are
//! never in it: `answers` (how exact a work's answers are is derived from the
//! engine's record and the pool's settings, docs/101 rule 15), `bound-at`
//! (when a value may change is said once, by the specification and the
//! record, docs/102 §4.4), and `costs` (a figure with no measurement behind
//! it on the hardware it lands on). The first two are
//! `serving/a-package-that-writes-what-is-derived`; a cost is
//! `serving/a-cost-without-provenance`, the rule records use for an unsourced
//! cost.
//!
//! The hole, measured before: a package's `shape:` is a partial deployment,
//! and the deployment group declares `work.*.answers`, `decided.*.bound-at`
//! and `changes[].costs`, so all three loaded clean in a package.
//!
//! Mutation, measured: delete the `answers` loop of `package_alone` in
//! `serving/packages.rs` (accept `answers: exact` in a package) and
//! `answers_in_a_package_are_refused` fails.

mod serving_support;

use serving_support::{assert_refused, check, edited};

const TREE: &str = "serving-five-packages";

#[test]
fn answers_in_a_package_are_refused() {
    let copy = edited(
        TREE,
        "packages/tiers/1/package.yaml",
        "shape:\n",
        "shape:\n  work:\n    write-output: {answers: exact}\n",
    );
    let out = check(&copy);
    assert_refused(&out, "serving/a-package-that-writes-what-is-derived");
    assert!(out.stdout.contains("'tiers@1' writes 'answers'"), "{}", out.stdout);
}

#[test]
fn a_bind_time_in_a_package_is_refused() {
    let copy = edited(
        TREE,
        "packages/tiers/1/package.yaml",
        "    quantile: p95",
        "    quantile: p95\n    bound-at: start",
    );
    let out = check(&copy);
    assert_refused(&out, "serving/a-package-that-writes-what-is-derived");
    assert!(out.stdout.contains("('bound-at')"), "{}", out.stdout);
}

#[test]
fn a_cost_in_a_package_is_refused() {
    let copy = edited(
        TREE,
        "packages/experts/1/package.yaml",
        "      runs-on: {keep-together: {level: rack, mode: pack}}\n",
        "      runs-on: {keep-together: {level: rack, mode: pack}}\n  changes:\n    - {does: resize, costs: {pause: {value: 30s, provenance: {source: a guess}}}}\n",
    );
    let out = check(&copy);
    assert_refused(&out, "serving/a-cost-without-provenance");
    assert!(out.stdout.contains("'experts@1' writes what a change costs"), "{}", out.stdout);
}
