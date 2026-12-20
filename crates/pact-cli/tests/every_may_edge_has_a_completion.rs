//! **Every may-edge has a completion** (docs/102 §4.2, §6.2; acceptance 102-7).
//!
//! An edge exists in two strengths: a **may**-edge where what the pools
//! `can-run` allows it, a **does**-edge where what they `runs` and the route
//! make it happen. The check holds the may-edges, not only the does-edges, to
//! a completion — a written hand-off, or a default an engine record gives
//! with its source — so a later change of `runs` (the one live change that
//! can make a new hand-off necessary, docs/101 §6.3) never needs a hand-off
//! nobody checked. Kept state reached beyond a reading pool's unit is an edge
//! of its own (the keep family), completed by a reload hand-off, or by the
//! keep token's `in-place: yes` when nothing is kept beyond the machine.
//!
//! The fixture `swap`: two pools that can each read and write; today `front`
//! reads and `back` writes. The step `read-input → write-output` does cross
//! `front → back`, and may cross `back → front` the day a change swaps them.
//!
//! The hole, measured before: deleting the `backward` hand-off loaded clean,
//! and so did a conversation cache in a shared store with no reload.
//!
//! Mutation (docs/102 test 7: "derive edges from does-edges only"), measured:
//! drop the `if may { out.push(...) }` arm of the cut family in
//! `serving/edges.rs` `derive` and `the_swap_back_needs_its_hand_off_before_any_change`
//! fails (the check passes), and so does
//! `an_engine_that_reads_its_own_machines_cache_in_place_needs_no_reload`
//! (the written `backward` hand-off becomes one nothing needs). Drop the keep
//! family and four of the five fail: the two refusals pass, and the two clean
//! cases warn that their reload is a hand-off nothing needs.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-split";
const SWAP: &str = "deployments/swap/deployment.yaml";
const SPLIT: &str = "deployments/split/deployment.yaml";
const REMOTE: &str = "deployments/remote/deployment.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const RULE: &str = "serving/a-derived-edge-with-no-completion";

const BACKWARD: &str = "  backward:
    from: back
    to: front
    carries: kv
    every: request
    over: [rdma]
    protocol: kv/connector-a
";

#[test]
fn the_swap_back_needs_its_hand_off_before_any_change() {
    let said = check(edited(TREE, SWAP, BACKWARD, ""));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    // It may happen; it does not yet: not the rule for a step that does.
    assert_eq!(
        said.count("serving/a-hand-off-nobody-carries"),
        0,
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains(
            "'back' can run 'read-input' and 'front' can run 'write-output', and the route goes \
             from 'read-input' to 'write-output'"
        ),
        "{}",
        said.stdout
    );
}

#[test]
fn a_pool_that_cannot_run_the_other_side_needs_no_hand_off_back() {
    // `back` may no longer read: the edge back → front cannot happen.
    assert_clean(&check(edited_all(
        TREE,
        &[
            (SWAP, BACKWARD, ""),
            (
                SWAP,
                "    can-run: [read-input, write-output]\n    runs: [write-output]\n",
                "    can-run: [write-output]\n    runs: [write-output]\n",
            ),
        ],
    )));
}

#[test]
fn a_cache_beyond_the_unit_needs_its_reload() {
    let said = check(edited(
        TREE,
        SPLIT,
        "  reload:\n    from: conversations\n    to: readers\n    carries: kv\n    every: turn\n",
        "",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("nothing brings it from 'conversations' to 'readers'"),
        "{}",
        said.stdout
    );
}

#[test]
fn an_engine_that_reads_its_own_machines_cache_in_place_needs_no_reload() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (
                SPLIT,
                "  reload:\n    from: conversations\n    to: readers\n    carries: kv\n    every: turn\n",
                "",
            ),
            (
                ENGINE,
                "    grows: yes\n",
                "    grows: yes\n    in-place: yes\n",
            ),
        ],
    )));
}

#[test]
fn a_cache_in_a_shared_store_needs_its_reload() {
    let said = check(edited_all(
        TREE,
        &[
            (
                REMOTE,
                "hand-offs:\n  reload:\n    from: conversations\n    to: together\n    carries: kv\n    every: turn\n    how: pull\n",
                "",
            ),
            // Reading it in place is no answer for a store on another machine.
            (
                ENGINE,
                "    grows: yes\n",
                "    grows: yes\n    in-place: yes\n",
            ),
        ],
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("kept beyond the machines of 'together'"),
        "{}",
        said.stdout
    );
}
