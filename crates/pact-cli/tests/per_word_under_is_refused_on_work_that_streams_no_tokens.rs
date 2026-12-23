//! A promise is refused on work it cannot measure (docs/101 test 34, §4.12d:
//! `serving/a-promise-this-work-cannot-be-measured-by`).
//!
//! The hole: `per-word-under` is a length of time, and a picture deployment can
//! carry one as easily as a chat deployment. A picture is made whole and sent
//! back whole, so there is no gap between streamed tokens to measure. What a
//! work streams is read from the engine's record (`work-kinds.<kind>.streams`),
//! never from the engine's name. Measured before the rule, on
//! `tests/trees/serving-families`' `image-a` with `per-word-under: 50ms`
//! added: `OK — loaded cleanly`.
//!
//! Mutation, measured: in `load::unmeasurable`, accept `per-word-under`
//! whatever streams and `a_gap_between_tokens_on_a_picture_is_refused` fails;
//! accept `keeps-pace` and `keeping_pace_on_text_is_refused` fails; drop the
//! note and `first_reply_on_work_that_streams_nothing_is_the_whole_answer`
//! fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-families";
const IMAGE: &str = "deployments/image-a/deployment.yaml";
const CHAT: &str = "deployments/chat-a/deployment.yaml";
const RULE: &str = "serving/a-promise-this-work-cannot-be-measured-by";

/// `chat-a` streams tokens and promises `per-word-under`; `listen-a` is sized
/// by `audio-seconds` and promises `keeps-pace`.
#[test]
fn promises_the_work_can_be_measured_by_are_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `per-word-under: 50ms` added to `image-a`'s promises.
#[test]
fn a_gap_between_tokens_on_a_picture_is_refused() {
    let out = check(edited(
        TREE,
        IMAGE,
        "  finishes-within: 4s\n",
        "  finishes-within: 4s\n  per-word-under: 50ms\n",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'draw' streams nothing"), "{}", out.stdout);
}

/// Mutation: the engine's record says `draw` streams `tokens` — the same
/// promise is then measurable. The decision is the record's, not the name's.
#[test]
fn the_record_decides_what_a_work_streams() {
    let out = check(edited_all(
        TREE,
        &[
            (IMAGE, "  finishes-within: 4s\n", "  finishes-within: 4s\n  per-word-under: 50ms\n"),
            ("engines/picture-engine.yaml", "streams: nothing", "streams: tokens"),
        ],
    ));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
}

/// Mutation: `keeps-pace: 1.0` added to `chat-a`, whose work neither streams
/// sound nor is sized by `audio-seconds`.
#[test]
fn keeping_pace_on_text_is_refused() {
    let out = check(edited(
        TREE,
        CHAT,
        "  per-word-under: 50ms\n",
        "  per-word-under: 50ms\n  keeps-pace: 1.0\n",
    ));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
}

/// Mutation: `first-reply-within: 2s` added to `image-a`. Not a mistake: it
/// measures the whole answer, and the checker says so in a note.
#[test]
fn first_reply_on_work_that_streams_nothing_is_the_whole_answer() {
    let out = check(edited(
        TREE,
        IMAGE,
        "  finishes-within: 4s\n",
        "  finishes-within: 4s\n  first-reply-within: 2s\n",
    ));
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert_eq!(out.severity_of(RULE), Some("note"), "{}", out.stdout);
    assert!(out.stdout.contains("whole answer"), "{}", out.stdout);
}

/// Mutation: `chat-a`'s token record made a `baseline` — the refusal arrives as
/// a note under the same rule, and nothing fails.
#[test]
fn a_baseline_record_reports_and_does_not_refuse() {
    let out = check(edited_all(
        TREE,
        &[
            (CHAT, "  per-word-under: 50ms\n", "  per-word-under: 50ms\n  keeps-pace: 1.0\n"),
            ("engines/token-engine.yaml", "record-basis: exact", "record-basis: baseline"),
        ],
    ));
    assert_eq!(out.severity_of(RULE), Some("note"), "{}", out.stdout);
    assert!(out.stdout.contains("reported, not enforced"), "{}", out.stdout);
}
