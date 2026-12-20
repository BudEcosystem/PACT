//! A drain never cuts a session short (docs/102 §5.4 (8), §6.2:
//! `serving/a-drain-shorter-than-a-session`).
//!
//! The hole: `drain-within` is a length of time and `session-seconds` a
//! spread of the load; each is correct alone. On a route that `sticks-by:
//! session`, a change that drains members faster than a session lasts cuts
//! live sessions off. Measured before the rule, on
//! `tests/trees/serving-families`' `listen-a` with `drain-within: 10s`
//! against a `session-seconds` p95 of 60: `OK — loaded cleanly`.
//!
//! `drain-within` is read by the schema's own reader of a length of time
//! (`pact_schema::coerce`, `Ty::Duration`), so `1m` and `60s` are one length.
//!
//! Mutation, measured: in `route::drain`, return before comparing and
//! `a_drain_shorter_than_a_session_is_refused` fails; drop the `abort` arm and
//! `aborting_on_purpose_is_clean` fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-families";
const LISTEN: &str = "deployments/listen-a/deployment.yaml";
const RULE: &str = "serving/a-drain-shorter-than-a-session";

#[test]
fn a_drain_as_long_as_a_session_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `drain-within: 120s` → `10s`, and → `59s`.
#[test]
fn a_drain_shorter_than_a_session_is_refused() {
    for short in ["10s", "59s"] {
        let out = check(edited(TREE, LISTEN, "drain-within: 120s", &format!("drain-within: {short}")));
        assert_refused(&out, RULE);
        assert_eq!(out.count(RULE), 1, "{short}: {}", out.stdout);
    }
}

/// Mutation: `drain-within: 120s` → `1m` — exactly the session's p95, and
/// written in minutes.
#[test]
fn a_drain_exactly_as_long_as_a_session_is_clean() {
    assert_clean(&check(edited(TREE, LISTEN, "drain-within: 120s", "drain-within: 1m")));
}

/// Mutation: `10s`, with `in-flight: drain` → `abort`.
#[test]
fn aborting_on_purpose_is_clean() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (LISTEN, "drain-within: 120s", "drain-within: 10s"),
            (LISTEN, "in-flight: drain", "in-flight: abort"),
        ],
    )));
}

/// Mutation: `10s`, with `sticks-by: session` → `caller`: no session is held
/// to one member, so a drain cuts none short.
#[test]
fn a_route_that_holds_no_session_is_not_asked() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (LISTEN, "drain-within: 120s", "drain-within: 10s"),
            (LISTEN, "sticks-by: session", "sticks-by: caller"),
        ],
    )));
}

// The session's length is the largest figure its `session-seconds` gives,
// not only its p95; and a change that migrates running sessions to another
// member cuts none short.
//
// Mutation, measured: read only `p95` in `route.rs::session_length` and
// `a_session_given_only_its_typical_or_at_most_length_is_held_to_it` fails;
// drop `"migrate"` from the skipped words in `drain` and
// `a_change_that_migrates_sessions_is_not_a_drain` fails.

#[test]
fn a_session_given_only_its_typical_or_at_most_length_is_held_to_it() {
    for dist in ["{typical: 400}", "{typical: 40, at-most: 600}"] {
        let out = check(edited(
            TREE,
            LISTEN,
            "session-seconds: {typical: 40, p95: 60}",
            &format!("session-seconds: {dist}"),
        ));
        assert_refused(&out, RULE);
    }
}

#[test]
fn a_change_that_migrates_sessions_is_not_a_drain() {
    let out = check(edited(TREE, LISTEN, "drain-within: 120s", "drain-within: 1s"));
    assert_refused(&out, RULE);
    let out = check(edited_all(
        TREE,
        &[(LISTEN, "in-flight: drain, drain-within: 120s", "in-flight: migrate, drain-within: 1s")],
    ));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
}
