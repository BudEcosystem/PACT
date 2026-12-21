//! Work no step of the route reaches is refused (research rule 1, docs/101
//! §8.1: `serving/work-nothing-reaches`).
//!
//! The hole: every name in a route is checked by `names: ^work`, so a
//! `starts-at:` that names a real work which no step leaves is, line by line,
//! correct. Measured before the rule, on `tests/trees/serving-routes` with
//! `one-a`'s `starts-at: read-input` changed to `starts-at: write-output`:
//! `pact check` said `OK — loaded cleanly` and exited 0, and `read-input` —
//! the work every request needs first — was never done.
//!
//! Mutation, measured: make `route::unreached` return at its top and
//! `a_start_no_step_leaves_strands_the_rest` and
//! `a_work_no_step_leads_to_is_refused` fail.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-routes";
const ONE: &str = "deployments/one-a/deployment.yaml";

#[test]
fn the_route_fixture_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

/// Mutation: `starts-at: read-input` → `starts-at: write-output`.
#[test]
fn a_start_no_step_leaves_strands_the_rest() {
    let out = check(edited(TREE, ONE, "starts-at: read-input", "starts-at: write-output"));
    assert_refused(&out, "serving/work-nothing-reaches");
    assert_eq!(out.count("serving/work-nothing-reaches"), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'read-input' is work this deployment lists"), "{}", out.stdout);
}

/// Mutation: the same start, with `also-starts-at: [read-input]` beside it —
/// a second start reaches the rest, so nothing is stranded.
#[test]
fn a_second_start_reaches_the_rest() {
    let out = check(edited(
        TREE,
        ONE,
        "starts-at: read-input",
        "starts-at: write-output\n  also-starts-at: [read-input]",
    ));
    assert_clean(&out);
}

/// Mutation: a third work, `spare`, listed and run, with no step to it.
#[test]
fn a_work_no_step_leads_to_is_refused() {
    let out = check(edited_all(
        TREE,
        &[
            (
                ONE,
                "work:\n",
                "work:\n  spare: {kind: write-output, counted-in: tokens, hands-on-every: step}\n",
            ),
            (ONE, "runs: [read-input, write-output]", "runs: [read-input, write-output, spare]"),
            (ONE, "can-run: [read-input, write-output]", "can-run: [read-input, write-output, spare]"),
        ],
    ));
    assert_refused(&out, "serving/work-nothing-reaches");
    assert_eq!(out.count("serving/work-nothing-reaches"), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'spare'"), "{}", out.stdout);
}

/// A `starts-at:` that names no work is the schema's to refuse, once: the
/// route rule says nothing about what such a start reaches.
#[test]
fn a_start_that_names_nothing_is_said_once() {
    let out = check(edited(TREE, ONE, "starts-at: read-input", "starts-at: read-inptu"));
    assert_refused(&out, "schema/no-such-name");
    assert_eq!(out.count("serving/work-nothing-reaches"), 0, "{}", out.stdout);
}

/// The other direction: a work a request reaches that leads nowhere near the
/// answer. With `one-a` answering from `read-input`, the route still steps on
/// to `write-output`, which no step leads back from:
/// `serving/work-that-never-reaches-the-answer`.
///
/// Mutation, measured: make `route.rs::dead_ends` return at once and this
/// test fails; the fixture's loop (`check` → `draft` → `check`) leads back to
/// the answer and stays clean (`the_route_fixture_checks_clean`).
#[test]
fn a_work_that_never_reaches_the_answer_is_refused() {
    let out = check(edited(TREE, ONE, "answers-from: write-output", "answers-from: read-input"));
    assert_refused(&out, "serving/work-that-never-reaches-the-answer");
    assert!(out.stdout.contains("'write-output'"), "{}", out.stdout);
}

/// docs/102 §6.8 and Q1 (closed): a scorer the gateway has not built in is
/// answered by an operator pool, an ordinary pool running a `score` work.
/// The gateway asks that pool when it chooses a member, so the chooser
/// (`route.chooses-by[].by-pool`) reaches its work, and its answer goes to
/// the chooser rather than to the caller. `tests/trees/serving-fresh`'s
/// `chat-one` writes no step to its `score` work and is clean; with the
/// chooser no longer naming the pool, nothing reaches it.
///
/// Mutation, measured: `Graph::chosen_by` returning nothing refuses
/// `chat-one`'s `score` and fails the first assertion; counting a work run
/// by any pool of the deployment as chosen fails the second.
#[test]
fn a_work_a_chooser_asks_its_pool_for_is_reached() {
    const FRESH: &str = "serving-fresh";
    const CHAT_ONE: &str = "deployments/chat-one/deployment.yaml";
    assert_clean(&check_with(&["--deny-warnings"], tree(FRESH)));
    let out = check(edited(
        FRESH,
        CHAT_ONE,
        "    - {scorer: fx-scorer, by-pool: fx-pool-scorers}",
        "    - {scorer: fx-scorer}",
    ));
    assert_refused(&out, "serving/work-nothing-reaches");
    assert_eq!(out.count("serving/work-nothing-reaches"), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'score' is work this deployment lists"), "{}", out.stdout);
}
