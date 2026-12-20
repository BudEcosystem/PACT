//! A load says every quantity its work is sized by (docs/101 test 33, §4.12b:
//! `serving/a-load-that-does-not-say-what-sizes-it`), and every size and rate
//! it writes reads one way (`serving/a-quantity-that-does-not-read`).
//!
//! The hole: `expects.requests` is a list of shapes whose quantities are each
//! optional, so a picture deployment's load can leave out `steps` and still be
//! a correct document — and nothing can size a picture-making work without the
//! step count. What a work is sized by is read from its engine record
//! (`work-kinds.<kind>.sized-by`). Measured before the rule, on
//! `tests/trees/serving-families`' `image-a` with `steps` taken out:
//! `OK — loaded cleanly`. Distribution and rate values are text, so before the
//! second rule `image-size: {typical: big}` and `rate-at-least: {images: lots}`
//! loaded too.
//!
//! Mutation, measured: in `load::unsized_load`, return at the top and
//! `an_image_load_without_steps_is_refused` fails; in `load::unreadable`, skip
//! the distributions and `a_picture_size_that_does_not_read_is_refused` fails,
//! skip the rates and `a_rate_that_does_not_read_is_refused` fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-families";
const IMAGE: &str = "deployments/image-a/deployment.yaml";
const SIZED: &str = "serving/a-load-that-does-not-say-what-sizes-it";
const READS: &str = "serving/a-quantity-that-does-not-read";

#[test]
fn every_load_in_the_fixture_says_what_sizes_its_work() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `steps` taken out of `image-a`'s request shape.
#[test]
fn an_image_load_without_steps_is_refused() {
    let out = check(edited(TREE, IMAGE, ", steps: {typical: 4, at-most: 8}}", "}"));
    assert_refused(&out, SIZED);
    assert_eq!(out.count(SIZED), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'steps'"), "{}", out.stdout);
}

/// Mutation: `steps` moved from `out:` to `in:` — either side says it.
#[test]
fn a_quantity_said_on_either_side_is_said() {
    let out = check(edited_all(
        TREE,
        &[
            (IMAGE, ", steps: {typical: 4, at-most: 8}}", "}"),
            (
                IMAGE,
                "in: {text-tokens: {typical: 60, at-most: 300}}",
                "in: {text-tokens: {typical: 60, at-most: 300}, steps: {typical: 4}}",
            ),
        ],
    ));
    assert_clean(&out);
}

/// Mutation: `image-a`'s whole `expects:` taken out. A deployment that says no
/// load is not sized, and not refused.
#[test]
fn a_deployment_with_no_load_is_not_asked() {
    let text = std::fs::read_to_string(tree(TREE).join(IMAGE)).unwrap();
    let from = &text[text.find("expects:").unwrap()..];
    let out = check(edited(TREE, IMAGE, from, ""));
    assert_eq!(out.count(SIZED), 0, "{}", out.stdout);
    assert!(out.ok, "{}", out.stdout);
}

/// Mutation: `image-size: {typical: 1024x1024}` → `{typical: big}`.
#[test]
fn a_picture_size_that_does_not_read_is_refused() {
    let out = check(edited(TREE, IMAGE, "{typical: 1024x1024}", "{typical: big}"));
    assert_refused(&out, READS);
    assert_eq!(out.count(READS), 1, "{}", out.stdout);
}

/// Mutation: `steps: {typical: 4, ...}` → `{typical: 4x4, ...}` — only a
/// picture's size is a width by a height.
#[test]
fn a_count_written_as_a_size_is_refused() {
    let out = check(edited(TREE, IMAGE, "steps: {typical: 4,", "steps: {typical: 4x4,"));
    assert_refused(&out, READS);
}

/// Mutation: `rate-at-least: {images: 20 per minute}` → `{images: lots}`, and →
/// `{images: 20 per day}`.
#[test]
fn a_rate_that_does_not_read_is_refused() {
    for bad in ["lots", "20 per day"] {
        let out = check(edited(TREE, IMAGE, "{images: 20 per minute}", &format!("{{images: {bad}}}")));
        assert_refused(&out, READS);
        assert_eq!(out.count(READS), 1, "{bad}: {}", out.stdout);
    }
}

/// Mutation: `20 per minute` → `30 per second per stream`, which reads.
#[test]
fn a_rate_per_stream_reads() {
    assert_clean(&check(edited(
        TREE,
        IMAGE,
        "{images: 20 per minute}",
        "{images: 30 per second per stream}",
    )));
}

// A size is a distribution: `at-least` ≤ `typical` ≤ `p95` ≤ `at-most`, and a
// check against a limit reads its largest figure (`load::largest`). Shares
// are fractions that add up to 1, and a session's turns are a count. A split
// or a per-call limit is at least one.
//
// Mutation, measured: make `load_figures` return at once and
// `figures_out_of_order_are_refused`, `shares_that_are_not_the_whole_load_are_refused`
// and `turns_that_are_not_a_count_are_refused` fail; read only `at-most`
// and `typical` in `too_much_per_call` and
// `a_p95_over_the_engine_s_limit_is_refused` fails; put the floor of
// `quantity-counts` back at 0 and `a_split_of_nothing_is_refused` fails.

const DECIDE: &str = "deployments/decide/deployment.yaml";
const ORDER: &str = "serving/a-distribution-out-of-order";
const PER_CALL: &str = "serving/more-per-call-than-the-engine-takes";

fn decide(changes: &[(&str, &str)]) -> Outcome {
    let changes: Vec<(&str, &str, &str)> = changes.iter().map(|(a, b)| (DECIDE, *a, *b)).collect();
    check(edited_example(&changes))
}

#[test]
fn figures_out_of_order_are_refused() {
    for bad in ["{typical: 200, at-most: 10}", "{typical: 600, p95: 9000, at-most: 4000}", "{at-least: 50, typical: 16}"] {
        let out = decide(&[("questions: {typical: 16, at-most: 200}", &format!("questions: {bad}"))]);
        assert_refused(&out, ORDER);
    }
}

#[test]
fn a_p95_over_the_engine_s_limit_is_refused() {
    let out = decide(&[("  splits: {questions: 64}\n", ""), ("questions: {typical: 16, at-most: 200}", "questions: {typical: 16, p95: 500}")]);
    assert_refused(&out, PER_CALL);
    assert!(out.stdout.contains("(its `p95`)"), "{}", out.stdout);
}

#[test]
fn a_split_still_too_large_is_told_to_shrink_not_to_add_one() {
    let out = decide(&[("splits: {questions: 64}", "splits: {questions: 100}")]);
    assert_refused(&out, PER_CALL);
    assert!(out.stdout.contains("Make `route.splits.questions` at most 64"), "{}", out.stdout);
    assert!(!out.stdout.contains("Add `splits:"), "{}", out.stdout);
}

#[test]
fn a_split_of_nothing_is_refused() {
    let out = decide(&[("splits: {questions: 64}", "splits: {questions: 0}")]);
    assert_refused(&out, "schema/below-the-floor");
}

#[test]
fn shares_that_are_not_the_whole_load_are_refused() {
    for bad in ["0.3", "5"] {
        let out = decide(&[("    - share: 1\n", &format!("    - share: {bad}\n"))]);
        assert_refused(&out, READS);
    }
}

#[test]
fn turns_that_are_not_a_count_are_refused() {
    for bad in ["lots", "-5", "0"] {
        let out = check(edited_example(&[(
            "deployments/chat-b-pd/deployment.yaml",
            "per-session: \"5\"",
            &format!("per-session: \"{bad}\""),
        )]));
        assert_refused(&out, READS);
    }
    let out = check(edited_example(&[(
        "deployments/chat-b-pd/deployment.yaml",
        "per-session: \"5\"",
        "per-session: \"2-6\"",
    )]));
    assert_clean(&out);
}

/// A pace is at least real time (docs/101 §4.12d): the `pace:` rows of
/// `spec/serving-fit.yaml`, held by a unit test in `serving/load.rs`.
///
/// Mutation, measured: make `load::pace` accept any number and this test
/// fails.
#[test]
fn a_pace_slower_than_real_time_is_refused() {
    for bad in ["0.5", "-3"] {
        let out = check(edited_example(&[(
            "deployments/speak/deployment.yaml",
            "keeps-pace: 1.0",
            &format!("keeps-pace: {bad}"),
        )]));
        assert_refused(&out, "serving/a-pace-slower-than-real-time");
    }
}
