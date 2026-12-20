//! **Whatever loses anything reaches the work it serves** (docs/101 §4.2,
//! §8.1 rule 15, acceptance 9; docs/102 §4.4, §4.7 A2).
//!
//! A work's `answers:` is derived from what lies on its path: every token with
//! `lossy: yes` — a codec a hand-off or a kept store is `packed-as`, a setting
//! written at a value the engine lists under `lossy-values:` — and every
//! `stale-at-most:` other than `none` makes the work `approximate`, and so
//! does anything upstream of it on the route. A written `answers:` that claims
//! more is refused with `serving/approximate-answers-unmarked`, naming the
//! line that holds it down. Leaving `answers:` out is always clean.
//!
//! The hole, measured before: `answers:` was a closed word nothing read, so
//! `split` with its `kv` hand-off `packed-as: fp8` — a codec the engine marks
//! `lossy: yes` — beside `answers: exact` checked clean, and an agent bound to
//! it was told its answers were exactly the model's.
//!
//! Mutation, measured: let a `packed-as` codec that loses bits sit under
//! `answers: exact` — return at the top of `Walk::codec` in `answers.rs` —
//! and `a_lossy_codec_on_a_hand_off_reaches_the_work_it_feeds` fails, the
//! check passing clean (and `a_codec_nobody_lists_decides_nothing_and_says_so`
//! loses its note). Return at the top of `Walk::stale` and
//! `a_stale_cache_reaches_every_work_downstream_of_it` and
//! `a_stale_hand_off_reaches_the_work_it_feeds` fail. Drop the walk back along
//! the route (`path_of` returning the work alone) and
//! `a_stale_cache_reaches_every_work_downstream_of_it` fails, refusing one
//! work instead of two.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, edited_all, tree};

const TREE: &str = "serving-answers";
const SPLIT: &str = "deployments/split/deployment.yaml";
const UNMARKED: &str = "serving/approximate-answers-unmarked";
const NARROWER: &str = "serving/a-narrower-precision-unmarked";

const KV_PROTOCOL: &str = "    protocol: kv/connector-a\n";

#[test]
fn the_fixture_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

/// One edit: the `kv` hand-off gains `packed-as: fp8`.
#[test]
fn a_lossy_codec_on_a_hand_off_reaches_the_work_it_feeds() {
    let root = edited(
        TREE,
        SPLIT,
        KV_PROTOCOL,
        "    protocol: kv/connector-a\n    packed-as: fp8\n",
    );
    let said = check(&root);
    assert_refused(&said, UNMARKED);
    // Only `write-output` reads what the hand-off carries; `read-input`
    // produced it and keeps its class.
    assert_eq!(said.count(UNMARKED), 1, "{}", said.stdout);
    assert!(
        said.stdout
            .contains("`write-output` in the deployment `split`"),
        "{}",
        said.stdout
    );
    assert!(said.stdout.contains("`packed-as: fp8`"), "{}", said.stdout);
    assert!(
        said.stdout.contains("Write `answers: approximate`"),
        "{}",
        said.stdout
    );
    assert_eq!(
        said.count(NARROWER),
        0,
        "a codec is not the pool's precision:\n{}",
        said.stdout
    );
}

/// A codec that loses nothing changes nothing.
#[test]
fn a_codec_that_loses_nothing_keeps_the_claim() {
    let root = edited(
        TREE,
        SPLIT,
        KV_PROTOCOL,
        "    protocol: kv/connector-a\n    packed-as: bf16\n",
    );
    assert_clean(&check(&root));
}

/// Unwritten, the class is derived and nothing is said.
#[test]
fn a_lossy_codec_with_no_answers_written_is_clean() {
    let root = edited_all(
        TREE,
        &[
            (
                SPLIT,
                KV_PROTOCOL,
                "    protocol: kv/connector-a\n    packed-as: fp8\n",
            ),
            (
                SPLIT,
                "hands-on-every: step, answers: exact}",
                "hands-on-every: step}",
            ),
        ],
    );
    assert_clean(&check(&root));
}

/// Writing the derived class beside the cause is clean too.
#[test]
fn a_lossy_codec_under_approximate_is_clean() {
    let root = edited_all(
        TREE,
        &[
            (
                SPLIT,
                KV_PROTOCOL,
                "    protocol: kv/connector-a\n    packed-as: fp8\n",
            ),
            (
                SPLIT,
                "hands-on-every: step, answers: exact}",
                "hands-on-every: step, answers: approximate}",
            ),
        ],
    );
    assert_clean(&check(&root));
}

/// One edit: the conversation cache may be read five seconds stale. It feeds
/// the readers, so both works — `read-input` and `write-output` after it on
/// the route — are approximate.
#[test]
fn a_stale_cache_reaches_every_work_downstream_of_it() {
    let root = edited(TREE, SPLIT, "stale-at-most: none", "stale-at-most: 5s");
    let said = check(&root);
    assert_refused(&said, UNMARKED);
    assert_eq!(said.count(UNMARKED), 2, "{}", said.stdout);
    assert!(said.stdout.contains("`5s` stale"), "{}", said.stdout);
}

/// One edit: a stale bound on the hand-off itself.
#[test]
fn a_stale_hand_off_reaches_the_work_it_feeds() {
    let root = edited(
        TREE,
        SPLIT,
        KV_PROTOCOL,
        "    protocol: kv/connector-a\n    stale-at-most: 2s\n",
    );
    let said = check(&root);
    assert_refused(&said, UNMARKED);
    assert_eq!(said.count(UNMARKED), 1, "{}", said.stdout);
}

/// `stale-at-most: 0s` is the same as `none`.
#[test]
fn a_stale_bound_of_nothing_changes_nothing() {
    let root = edited(TREE, SPLIT, "stale-at-most: none", "stale-at-most: 0s");
    assert_clean(&check(&root));
}

/// One edit: the pool writes a setting at a value the engine lists under
/// `lossy-values:`.
#[test]
fn a_setting_at_a_lossy_value_reaches_the_work() {
    let root = edited(
        TREE,
        "deployments/exact-one/deployment.yaml",
        "    models: [chat-model-a]\n",
        "    models: [chat-model-a]\n    settings: {spec.drafts-per-round: \"8\"}\n",
    );
    let said = check(&root);
    assert_refused(&said, UNMARKED);
    assert!(said.stdout.contains("`lossy-values:`"), "{}", said.stdout);
}

/// The same setting at a value that loses nothing keeps the claim.
#[test]
fn a_setting_at_a_value_that_loses_nothing_keeps_the_claim() {
    let root = edited(
        TREE,
        "deployments/exact-one/deployment.yaml",
        "    models: [chat-model-a]\n",
        "    models: [chat-model-a]\n    settings: {spec.drafts-per-round: \"2\"}\n",
    );
    assert_clean(&check(&root));
}

/// A codec no engine at either end lists decides nothing: the claim stands,
/// and a note says what was not decided.
#[test]
fn a_codec_nobody_lists_decides_nothing_and_says_so() {
    let root = edited(
        TREE,
        SPLIT,
        KV_PROTOCOL,
        "    protocol: kv/connector-a\n    packed-as: squeeze\n",
    );
    let said = check(&root);
    assert!(
        !said.told.iter().any(|(s, r)| s == "error" && r == UNMARKED),
        "{}",
        said.stdout
    );
    assert_eq!(said.severity_of(UNMARKED), Some("note"), "{}", said.stdout);
}
