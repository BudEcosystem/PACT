//! A route that crosses pools never falls back to any member (docs/102 test
//! 22, §6.8; `serving/a-fallback-the-route-cannot-survive`).
//!
//! The hole: `when-the-picker-is-down` is a closed choice, so `any-member` is
//! a correct value anywhere. On a route whose work runs on two pools, a member
//! picked at random can do only its own pool's step, and the request is lost
//! half-way. The same rule refuses `on-failure: recompute` on a hand-off whose
//! receiving pool cannot run the work that produced it. Measured before the
//! rule, on `tests/trees/serving-routes`'s `split-a`: both mutations below
//! said `OK — loaded cleanly`.
//!
//! Mutation, measured: in `route::picker_fallback`, let `any-member` through
//! (`"any-member" => return`) and `any_member_on_a_route_across_two_pools_is_refused`
//! fails; in `route::recompute`, skip `recompute` and
//! `recompute_where_the_receiver_cannot_run_the_work_is_refused` fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-routes";
const SPLIT: &str = "deployments/split-a/deployment.yaml";
const RULE: &str = "serving/a-fallback-the-route-cannot-survive";

/// `one-a` writes `when-the-picker-is-down: any-member`: one pool runs every
/// step, so any member can do all of it.
#[test]
fn any_member_on_a_route_one_pool_runs_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `split-a`'s `refuse` → `any-member`.
#[test]
fn any_member_on_a_route_across_two_pools_is_refused() {
    let out = check(edited(
        TREE,
        SPLIT,
        "when-the-picker-is-down: refuse",
        "when-the-picker-is-down: any-member",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'readers' and 'writers'"), "{}", out.stdout);
}

/// Mutation: `refuse` → `queue`, and → `aggregated-members-only`: neither sends
/// a request where it cannot go.
#[test]
fn the_other_fallbacks_survive_a_route_across_pools() {
    for word in ["queue", "aggregated-members-only"] {
        let out = check(edited(
            TREE,
            SPLIT,
            "when-the-picker-is-down: refuse",
            &format!("when-the-picker-is-down: {word}"),
        ));
        assert_clean(&out);
    }
}

/// Mutation: the `kv` hand-off's `on-failure: fail` → `recompute`, and
/// `writers` cannot run `read-input`.
#[test]
fn recompute_where_the_receiver_cannot_run_the_work_is_refused() {
    let out = check(edited(TREE, SPLIT, "on-failure: fail", "on-failure: recompute"));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("cannot run 'read-input'"), "{}", out.stdout);
}

/// Mutation: the same, with `read-input` added to `writers`' `can-run`.
#[test]
fn recompute_where_the_receiver_can_run_the_work_is_clean() {
    let out = check(edited_all(
        TREE,
        &[
            (SPLIT, "on-failure: fail", "on-failure: recompute"),
            (SPLIT, "can-run: [write-output]", "can-run: [read-input, write-output]"),
        ],
    ));
    assert_clean(&out);
}
