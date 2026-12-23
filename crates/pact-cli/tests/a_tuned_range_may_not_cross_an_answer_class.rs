//! **A tuned range may not cross an answer class** (docs/102 §5.4 (4), §6.2,
//! acceptance 11).
//!
//! A `decided:` entry `how: tuned` lets a tuner move a setting anywhere in
//! `within: [low, high]` while serving, with nobody asked and no eval run.
//! When that range reaches a value the engine lists under the setting's
//! `lossy-values:` (or the setting is `lossy: yes`), and some work through the
//! pool gives answers better than `approximate` at the value written, the
//! tuner would carry those answers across a class line:
//! `serving/a-tuned-range-that-changes-answers`. Unless the whole range is
//! what was gated — the works already `approximate` at the value written, or
//! written `approximate` — which is clean.
//!
//! The hole, measured before: `within: [1, 8]` on `spec.drafts-per-round`,
//! whose token lists `8` as changing answers, checked clean beside
//! `answers: verified`.
//!
//! Mutation, measured: let the tuner range into relaxed acceptance — skip
//! the call to `tuned_ranges` in `answers.rs` — and
//! `a_range_that_reaches_a_lossy_value_is_refused` and
//! `a_range_written_high_to_low_is_the_same_range` fail, each checking clean.
//! Drop the "already approximate" exemption (treat every work as better than
//! `approximate`) and `a_range_already_gated_as_approximate_is_clean` and
//! `a_setting_lossy_in_every_value_is_gated_by_writing_approximate` fail.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all, tree};

const TREE: &str = "serving-answers";
const DRAFTING: &str = "deployments/drafting/deployment.yaml";
const TUNED: &str = "serving/a-tuned-range-that-changes-answers";
const UNMARKED: &str = "serving/approximate-answers-unmarked";

/// `within: [1, 4]` stops short of `8`.
#[test]
fn a_range_short_of_every_lossy_value_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// One edit: the range reaches `8`.
#[test]
fn a_range_that_reaches_a_lossy_value_is_refused() {
    let said = check(edited(TREE, DRAFTING, "within: [1, 4]", "within: [1, 8]"));
    assert_refused(&said, TUNED);
    assert_eq!(said.count(TUNED), 1, "{}", said.stdout);
    assert!(said.stdout.contains("reaches `8`"), "{}", said.stdout);
    assert!(
        said.stdout.contains("gives `verified` answers"),
        "{}",
        said.stdout
    );
    assert_eq!(said.count(UNMARKED), 0, "{}", said.stdout);
}

/// The bounds may be written either way round.
#[test]
fn a_range_written_high_to_low_is_the_same_range() {
    let said = check(edited(TREE, DRAFTING, "within: [1, 4]", "within: [8, 2]"));
    assert_refused(&said, TUNED);
}

/// A range already at a lossy value, with the work written `approximate`, is
/// what was gated: nothing crosses.
#[test]
fn a_range_already_gated_as_approximate_is_clean() {
    let said = check(edited_all(
        TREE,
        &[
            (DRAFTING, "within: [1, 4]", "within: [1, 8]"),
            (
                DRAFTING,
                "{spec.drafts-per-round: \"4\"}",
                "{spec.drafts-per-round: \"8\"}",
            ),
            (DRAFTING, "answers: verified}", "answers: approximate}"),
        ],
    ));
    assert_clean(&said);
}

/// A range that is not tuned is not a tuner's to cross.
#[test]
fn a_free_range_is_not_a_tuned_one() {
    let said = check(edited_all(
        TREE,
        &[
            (DRAFTING, "within: [1, 4]", "within: [1, 8]"),
            (DRAFTING, "how: tuned", "how: free"),
        ],
    ));
    assert_eq!(said.count(TUNED), 0, "{}", said.stdout);
}

/// A whole setting marked `lossy: yes` makes every value of the range lossy;
/// the work written `approximate` beside it is clean.
#[test]
fn a_setting_lossy_in_every_value_is_gated_by_writing_approximate() {
    let said = check(edited_all(
        TREE,
        &[
            (
                "engines/token-engine.yaml",
                "    lossy-values: [\"8\"]\n",
                "    lossy: yes\n",
            ),
            (DRAFTING, "answers: verified}", "answers: approximate}"),
        ],
    ));
    assert_eq!(said.count(TUNED), 0, "{}", said.stdout);
    assert_eq!(said.count(UNMARKED), 0, "{}", said.stdout);
}
