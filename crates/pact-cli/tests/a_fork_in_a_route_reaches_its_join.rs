//! A fork in a route reaches its join (research rule 14, docs/101 §4.6).
//!
//! A workflow's `together` is one block whose stages all finish inside it, so
//! a branch that never comes back cannot be written there. A route's fork and
//! join are two steps — `together:` on one, `waits-for:` on another — so the
//! branch between them can miss the join, and a join can wait on requests
//! nothing started. Measured before the rules, on
//! `tests/trees/serving-routes`'s `fork-a`: with `waits-for:` taken out, and
//! with `together:` taken out, `pact check` said `OK — loaded cleanly`.
//!
//! Mutation, measured: in `route::forks_and_joins`, skip every fork and
//! `a_fork_with_no_join_is_refused` and
//! `a_member_that_branches_away_from_the_join_is_refused` fail, and so does
//! `a_fork_that_joins_is_clean` (with nothing counted as started, its join is
//! refused); skip every join and `a_join_with_nothing_started_is_refused`
//! fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-routes";
const FORK: &str = "deployments/fork-a/deployment.yaml";

#[test]
fn a_fork_that_joins_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `waits-for:` taken off the step out of `attempt`.
#[test]
fn a_fork_with_no_join_is_refused() {
    let out = check(edited(TREE, FORK, ", waits-for: {until: all}", ""));
    assert_refused(&out, "serving/a-fork-that-never-joins");
    assert_eq!(out.count("serving/a-fork-that-never-joins"), 1, "{}", out.stdout);
}

/// Mutation: `together:` taken off the step into `attempt`.
#[test]
fn a_join_with_nothing_started_is_refused() {
    let out = check(edited(TREE, FORK, ", together: {width: \"3\", shares: prefix}", ""));
    assert_refused(&out, "serving/a-join-with-nothing-forked");
    assert_eq!(out.count("serving/a-join-with-nothing-forked"), 1, "{}", out.stdout);
    assert_eq!(out.count("serving/a-fork-that-never-joins"), 0, "{}", out.stdout);
}

/// Mutation: a branch out of the fork, `attempt → tally`, that ends without
/// reaching the step that waits (the work `tally` added and run, so only the
/// branch is wrong).
#[test]
fn a_member_that_branches_away_from_the_join_is_refused() {
    let runs = "[read-input, attempt, combine]";
    let out = check(edited_all(
        TREE,
        &[
            (
                FORK,
                "work:\n",
                "work:\n  tally: {kind: combine, counted-in: tokens, hands-on-every: request}\n",
            ),
            (FORK, runs, "[read-input, attempt, combine, tally]"),
            (FORK, runs, "[read-input, attempt, combine, tally]"),
            (
                FORK,
                "    - {from: attempt, to: combine",
                "    - {from: attempt, to: tally}\n    - {from: attempt, to: combine",
            ),
        ],
    ));
    assert_refused(&out, "serving/a-fork-that-never-joins");
    assert_eq!(out.count("serving/a-fork-that-never-joins"), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'tally' never reaches"), "{}", out.stdout);
}

/// A step that starts and waits at once joins where it forks: nothing between
/// them can miss the join.
#[test]
fn a_step_that_starts_and_waits_at_once_is_clean() {
    let out = check(edited_all(
        TREE,
        &[
            (FORK, ", together: {width: \"3\", shares: prefix}", ""),
            (
                FORK,
                ", waits-for: {until: all}",
                ", together: {width: \"3\"}, waits-for: {until: any}",
            ),
        ],
    ));
    assert_clean(&out);
}
