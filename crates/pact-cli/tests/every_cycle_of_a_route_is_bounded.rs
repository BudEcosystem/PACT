//! Every circle of a route is bounded (docs/101 test 7; research rule 8:
//! `serving/a-route-that-can-go-round-forever`).
//!
//! The hole: `route.then` is a list of steps, each naming two real works, so a
//! draft and its check that hand back to each other are two correct lines. With
//! no `turns-at-most` and no `rounds:` the request goes round for ever. Measured
//! before the rule on `tests/trees/serving-routes`, `loop-a` with its
//! `rounds:` taken out: `OK — loaded cleanly`, exit 0.
//!
//! A loop inside one pool at a cadence finer than `request` is the engine's own
//! and is never walked by the route walker (docs/102 §4.2); it still needs a
//! bound, and `loop-a` is exactly that loop.
//!
//! Mutation, measured: in `route::round_forever`, treat every circle as
//! bounded (return before the walk) and `a_loop_with_no_bound_is_refused` and
//! `a_circle_that_misses_the_bounded_work_is_still_refused` fail; drop the
//! check of a `settings.` reference (`round_bound` returning early) and
//! `a_bound_that_names_a_setting_nobody_writes_is_refused` fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-routes";
const LOOP: &str = "deployments/loop-a/deployment.yaml";
const ROUNDS: &str = "  rounds:\n    - {work: draft, at-most: 4}\n";
const RULE: &str = "serving/a-route-that-can-go-round-forever";

#[test]
fn a_loop_bounded_by_rounds_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: the `rounds:` lines taken out.
#[test]
fn a_loop_with_no_bound_is_refused() {
    let out = check(edited(TREE, LOOP, ROUNDS, ""));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'check' and 'draft'"), "{}", out.stdout);
}

/// Mutation: `rounds:` replaced by `turns-at-most: 3`, which bounds every
/// circle of the route.
#[test]
fn turns_at_most_bounds_every_circle() {
    assert_clean(&check(edited(TREE, LOOP, ROUNDS, "  turns-at-most: 3\n")));
}

/// Mutation: `at-most: 4` → `at-most: settings.drafts-per-round`, a setting the
/// pool that runs `draft` writes.
#[test]
fn a_bound_held_in_a_setting_the_pool_writes_is_clean() {
    assert_clean(&check(edited(
        TREE,
        LOOP,
        "at-most: 4}",
        "at-most: settings.drafts-per-round}",
    )));
}

/// Mutation: `at-most: 4` → `at-most: settings.rounds-nobody-set`.
#[test]
fn a_bound_that_names_a_setting_nobody_writes_is_refused() {
    let out = check(edited(TREE, LOOP, "at-most: 4}", "at-most: settings.rounds-nobody-set}"));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'rounds-nobody-set'"), "{}", out.stdout);
}

/// Mutation: `at-most: 4` → `at-most: lots`, and → `at-most: 0`.
#[test]
fn a_bound_that_is_not_a_count_is_refused() {
    for bad in ["lots", "0"] {
        let out = check(edited(TREE, LOOP, "at-most: 4}", &format!("at-most: {bad}}}")));
        assert_refused(&out, RULE);
        assert_eq!(out.count(RULE), 1, "{bad}: {}", out.stdout);
    }
}

/// Mutation: one more step, `check → check`. The `rounds:` on `draft` bound
/// the circle through `draft`, and this one never passes it.
#[test]
fn a_circle_that_misses_the_bounded_work_is_still_refused() {
    let out = check(edited(
        TREE,
        LOOP,
        "    - {from: draft, to: check}\n",
        "    - {from: draft, to: check}\n    - {from: check, to: check}\n",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("do not bound it"), "{}", out.stdout);
}
