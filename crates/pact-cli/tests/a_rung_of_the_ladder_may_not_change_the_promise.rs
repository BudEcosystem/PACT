//! docs/101 test 23: a rung of the start-up ladder may change how a
//! deployment starts, never what it serves — not `promises:`, not a
//! `keeps.<k>.kept-apart-by`, not a pool's `models`
//! (`serving/a-fallback-that-changes-the-promise`); a pool's `precision` only
//! under the eval gate, said in a note. The last rung is stock — the engine's
//! own defaults alone — and a stock rung writes no settings
//! (`serving/a-ladder-that-does-not-end-stock`). A rung's `when:` names a
//! start check of the cluster or a boot failure of the pool's engine
//! (`serving/a-name-for-nothing`). And each rung, merged over the deployment
//! as an RFC 7386 patch, is checked as a whole deployment: what it breaks is
//! refused at the rung (docs/101 §4.11f).
//!
//! The fixture `tests/trees/serving-agent` writes three rungs: a smaller
//! device-memory share on a known boot failure, fewer requests at once on
//! the cluster's `node-memory` check, and a stock rung on `device-count`.
//!
//! Mutation, measured: letting a rung change `promises:` (the `promises`
//! row taken out of what a rung may not change) fails
//! `a_rung_that_changes_the_promises_is_refused`; taking out the
//! `kept-apart-by` rows fails `a_rung_that_changes_who_is_kept_apart_is_refused`;
//! the `models` rows, `a_rung_that_changes_the_models_is_refused`; not
//! checking the last rung fails `a_ladder_that_does_not_end_stock_is_refused`;
//! applying a rung without re-running the checks fails
//! `a_rung_that_breaks_the_deployment_is_refused_at_the_rung`; reporting the
//! precision change as an error fails `a_rung_that_changes_the_precision_is_noted`;
//! not checking a stock rung's settings fails
//! `a_ladder_that_does_not_end_stock_is_refused`; not checking `when:` fails
//! `a_rung_set_off_by_nothing_is_refused`.

mod serving_support;

use serving_support::*;

const PROMISE: &str = "serving/a-fallback-that-changes-the-promise";
const STOCK: &str = "serving/a-ladder-that-does-not-end-stock";
const NOTHING: &str = "serving/a-name-for-nothing";
const DEPLOYMENT: &str = "deployments/assist/deployment.yaml";
const RUNG_TWO: &str = "then: {pools: {together: {settings: {batch.max-running: \"32\"}}}}";

fn rung_two(then: &str) -> Outcome {
    check(edited("serving-agent", DEPLOYMENT, RUNG_TWO, then))
}

#[test]
fn the_fixture_is_clean() {
    assert_clean(&check(tree("serving-agent")));
}

#[test]
fn a_rung_that_changes_the_promises_is_refused() {
    let o = rung_two("then: {promises: {first-reply-within: 3s}}");
    assert_refused(&o, PROMISE);
    assert!(o.stdout.contains("Rung 2") && o.stdout.contains("`promises`"), "{}", o.stdout);
    let removed = rung_two("then: {promises: null}");
    assert_refused(&removed, PROMISE);
}

#[test]
fn a_rung_that_changes_who_is_kept_apart_is_refused() {
    let o = rung_two("then: {keeps: {conversations: {kind: kv, kept-apart-by: tenant}}}");
    assert_refused(&o, PROMISE);
    assert!(o.stdout.contains("`keeps.conversations.kept-apart-by`"), "{}", o.stdout);
}

#[test]
fn a_rung_that_changes_the_models_is_refused() {
    let o = rung_two("then: {pools: {together: {models: [other-model-b]}}}");
    assert_refused(&o, PROMISE);
    assert!(o.stdout.contains("`pools.together.models`"), "{}", o.stdout);
}

#[test]
fn a_rung_that_changes_the_precision_is_noted() {
    let p = edited_all(
        "serving-agent",
        &[
            ("engines/agent-engine.yaml", "  bf16:\n", "  fp8:\n    source: the engine's manual, number formats\n    bits: 8\n  bf16:\n"),
            (DEPLOYMENT, RUNG_TWO, "then: {pools: {together: {precision: {weights: fp8}}}}"),
        ],
    );
    let o = check(&p);
    assert!(o.ok, "a precision change is the gate's to hold, not the checker's:\n{}", o.stdout);
    assert_eq!(o.severity_of(PROMISE), Some("note"), "{}", o.stdout);
    assert!(o.stdout.contains("eval gate"), "{}", o.stdout);
}

#[test]
fn a_ladder_that_does_not_end_stock_is_refused() {
    let o = check(edited("serving-agent", DEPLOYMENT, "    stock: yes\n", "    stock: no\n"));
    assert_refused(&o, STOCK);
    assert!(o.stdout.contains("The last rung"), "{}", o.stdout);
    let writes = check(edited(
        "serving-agent",
        DEPLOYMENT,
        "    stock: yes\n",
        "    stock: yes\n    then: {pools: {together: {settings: {batch.max-running: \"8\"}}}}\n",
    ));
    assert_refused(&writes, STOCK);
    assert!(writes.stdout.contains("says `stock: yes` and writes settings"), "{}", writes.stdout);
}

#[test]
fn a_rung_set_off_by_nothing_is_refused() {
    let o = check(edited("serving-agent", DEPLOYMENT, "  - when: node-memory\n", "  - when: disk-space\n"));
    assert_refused(&o, NOTHING);
    assert!(o.stdout.contains("'node-memory'") && o.stdout.contains("'boot-failed:out-of-device-memory'"), "{}", o.stdout);
    let boot = check(edited("serving-agent", DEPLOYMENT, "when: boot-failed:out-of-device-memory", "when: boot-failed:out-of-disk"));
    assert_refused(&boot, NOTHING);
}

#[test]
fn a_rung_that_breaks_the_deployment_is_refused_at_the_rung() {
    let o = rung_two("then: {pools: {together: {settings: {batch.no-such-setting: \"32\"}}}}");
    assert_refused(&o, "serving/an-engine-that-cannot");
    assert!(o.stdout.contains("With rung 2 of `if-it-will-not-start:` (`when: node-memory`)"), "{}", o.stdout);
    assert!(o.stdout.contains("deployment.yaml:51:"), "refused at the rung's line:\n{}", o.stdout);
    assert_eq!(o.count("serving/an-engine-that-cannot"), 1, "the deployment as written is not refused:\n{}", o.stdout);
}
