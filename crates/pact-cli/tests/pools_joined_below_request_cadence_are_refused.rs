//! **Pools joined below request cadence are refused** (docs/102 §4.3, §5.4 (2)
//! and (4); acceptance 102-8).
//!
//! Something handed on every step or every layer means neither side can take
//! a step without the other: one failure domain, one rollout, one count — one
//! unit, never two pools. So a route step between two pools whose works both
//! hand on finer than a `chunk`, and a hand-off between two pools written
//! `every:` that often, are refused with
//! `serving/pools-joined-below-request-cadence`. `chunk` crosses, as a stream
//! edge. The decisions are the `cadences:` rows of `spec/serving-fit.yaml`,
//! which a unit test in `serving/edges.rs` holds the code to.
//!
//! The draft–verify case: a drafter on its own pool hands on every step to
//! the pool that verifies, and back (docs/102 §5.4 (4) note). On one pool the
//! loop is the engine's own and nothing crosses; that half is the unit test
//! `a_draft_verify_loop_on_one_pool_is_not_walked`.
//!
//! The hole, measured before: both cases loaded clean.
//!
//! Mutation (docs/102 test 8: "accept AFD as two pools with a layer edge"),
//! measured: make `crosses_pools` answer `Some(true)` for every cadence and
//! the four refusals below fail; the two clean cases still pass.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-split";
const SPLIT: &str = "deployments/split/deployment.yaml";
const RULE: &str = "serving/pools-joined-below-request-cadence";

const READ: &str =
    "  read-input: {kind: read-input, counted-in: tokens, hands-on-every: request}\n";

#[test]
fn draft_and_verify_on_two_pools_are_refused() {
    // Both works hand on every step, and run on two pools.
    let said = check(edited(
        TREE,
        SPLIT,
        READ,
        "  read-input: {kind: read-input, counted-in: tokens, hands-on-every: step}\n",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "the step, once:\n{}", said.stdout);
    // The fix is one pool, so no hand-off is asked for as well.
    assert_eq!(
        said.count("serving/a-hand-off-nobody-carries"),
        0,
        "{}",
        said.stdout
    );
    assert!(said.stdout.contains("every 'step'"), "{}", said.stdout);
}

#[test]
fn a_layer_edge_between_two_pools_is_refused_and_its_hand_off_is_not_asked_for() {
    let said = check(edited_all(
        TREE,
        &[
            (
                SPLIT,
                READ,
                "  read-input: {kind: read-input, counted-in: tokens, hands-on-every: layer}\n",
            ),
            (
                SPLIT,
                "  write-output: {kind: write-output, counted-in: tokens, hands-on-every: step}\n",
                "  write-output: {kind: write-output, counted-in: tokens, hands-on-every: layer}\n",
            ),
            (SPLIT, "    every: request\n", "    every: layer\n"),
        ],
    ));
    assert_refused(&said, RULE);
    assert_eq!(
        said.count(RULE),
        1,
        "the step, not the hand-off again:\n{}",
        said.stdout
    );
}

#[test]
fn a_hand_off_every_step_between_two_pools_is_refused() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    every: request\n",
        "    every: step\n",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("The hand-off 'kv' joins the pools 'readers' and 'writers' every 'step'"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_hand_off_every_round_between_two_pools_is_refused() {
    assert_refused(
        &check(edited(
            TREE,
            SPLIT,
            "    every: request\n",
            "    every: round\n",
        )),
        RULE,
    );
}

#[test]
fn a_stream_crosses_once_a_chunk() {
    assert_clean(&check(edited(
        TREE,
        SPLIT,
        "    every: request\n",
        "    every: chunk\n",
    )));
    assert_clean(&check(edited(
        TREE,
        SPLIT,
        READ,
        "  read-input: {kind: read-input, counted-in: tokens, hands-on-every: chunk}\n",
    )));
}

#[test]
fn a_hand_off_from_a_cache_every_step_joins_no_two_pools() {
    // `every:` finer than a request between a keep and a pool is not this rule.
    let said = check(edited(
        TREE,
        SPLIT,
        "    every: turn\n",
        "    every: step\n",
    ));
    assert_eq!(said.count(RULE), 0, "{}", said.stdout);
}
