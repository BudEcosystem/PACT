//! **A pool run in fewer bits than the model was published in is
//! approximate** (docs/101 §4.11a, §4.12i, acceptance 21).
//!
//! Rule 15 gets a typed input instead of reading engine flags: a pool's
//! `precision:` (`weights`, `kv`, `activations`) whose engine token holds
//! fewer `bits:` than the format of the model row's `checkpoint-precision`
//! makes every work the pool runs `approximate`, and so every work after it on
//! the route. Writing a better class beside it is
//! `serving/a-narrower-precision-unmarked` — said instead of
//! `serving/approximate-answers-unmarked` for that cause, so one mistake draws
//! one message. A fact that is not known (a precision with no `bits:`, a
//! model row with no `checkpoint-precision`) decides nothing, and a note says
//! so.
//!
//! The hole, measured before: `precision.weights: q8` on a model published in
//! `bf16`, beside `answers: exact`, checked clean.
//!
//! Mutation, measured: read precision from engine flags only — skip the call
//! to `Walk::precision` in `answers.rs`, so only `settings:` are read — and six
//! tests fail: the four refusals (`eight_bit_weights_under_exact_are_refused`,
//! `…_under_verified_…`, `eight_bit_kept_state_under_exact_is_refused`,
//! `a_lossy_precision_draws_one_message_not_two`) and the two notes. Report
//! the narrower precision under `serving/approximate-answers-unmarked`
//! instead and the same four refusals fail.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-answers";
const QUANTISED: &str = "deployments/quantised/deployment.yaml";
const UNMARKED: &str = "serving/approximate-answers-unmarked";
const NARROWER: &str = "serving/a-narrower-precision-unmarked";

const WRITE: &str = "hands-on-every: step}";

fn claims(class: &str) -> String {
    format!("hands-on-every: step, answers: {class}}}")
}

/// Unwritten, `approximate` is derived and nothing is said.
#[test]
fn eight_bit_weights_with_no_answers_written_are_clean() {
    assert_clean(&check(serving_support::tree(TREE)));
}

/// One edit: `write-output` claims `exact` beside eight-bit weights.
#[test]
fn eight_bit_weights_under_exact_are_refused() {
    let said = check(edited(TREE, QUANTISED, WRITE, &claims("exact")));
    assert_refused(&said, NARROWER);
    assert_eq!(said.count(NARROWER), 1, "{}", said.stdout);
    assert_eq!(
        said.count(UNMARKED),
        0,
        "one mistake, one message:\n{}",
        said.stdout
    );
    assert!(said.stdout.contains("`q8` (8 bits)"), "{}", said.stdout);
    assert!(said.stdout.contains("16 bits of `bf16`"), "{}", said.stdout);
}

/// `verified` is better than `approximate` too.
#[test]
fn eight_bit_weights_under_verified_are_refused() {
    let said = check(edited(TREE, QUANTISED, WRITE, &claims("verified")));
    assert_refused(&said, NARROWER);
}

/// Writing the derived class is clean, and so is `unverified`, which is
/// treated as `approximate`.
#[test]
fn eight_bit_weights_under_approximate_are_clean() {
    assert_clean(&check(edited(
        TREE,
        QUANTISED,
        WRITE,
        &claims("approximate"),
    )));
    assert_clean(&check(edited(
        TREE,
        QUANTISED,
        WRITE,
        &claims("unverified"),
    )));
}

/// The checkpoint's own format is not narrower.
#[test]
fn the_checkpoints_own_format_is_not_narrower() {
    let said = check(edited_all(
        TREE,
        &[
            (
                QUANTISED,
                "precision: {weights: q8}",
                "precision: {weights: bf16}",
            ),
            (QUANTISED, WRITE, &claims("exact")),
        ],
    ));
    assert_clean(&said);
}

/// Kept attention state in eight bits is narrower too.
#[test]
fn eight_bit_kept_state_under_exact_is_refused() {
    let said = check(edited_all(
        TREE,
        &[
            (QUANTISED, "precision: {weights: q8}", "precision: {kv: q8}"),
            (QUANTISED, WRITE, &claims("exact")),
        ],
    ));
    assert_refused(&said, NARROWER);
}

/// `fp8` is both eight bits and `lossy: yes`: one cause, one message, under
/// the narrower-precision rule.
#[test]
fn a_lossy_precision_draws_one_message_not_two() {
    let said = check(edited_all(
        TREE,
        &[
            (
                QUANTISED,
                "precision: {weights: q8}",
                "precision: {weights: fp8}",
            ),
            (QUANTISED, WRITE, &claims("exact")),
        ],
    ));
    assert_refused(&said, NARROWER);
    assert_eq!(said.count(NARROWER), 1, "{}", said.stdout);
    assert_eq!(said.count(UNMARKED), 0, "{}", said.stdout);
}

/// A precision the engine lists without `bits:` decides nothing; the claim
/// stands and a note says what was not decided.
#[test]
fn a_precision_with_no_bits_decides_nothing_and_says_so() {
    let said = check(edited_all(
        TREE,
        &[
            (
                "engines/token-engine.yaml",
                "    source: the engine's manual, eight-bit weights\n    bits: 8\n",
                "    source: the engine's manual, eight-bit weights\n",
            ),
            (QUANTISED, WRITE, &claims("exact")),
        ],
    ));
    assert!(
        said.ok,
        "nothing decided, nothing refused:\n{}",
        said.stdout
    );
    assert_eq!(said.severity_of(NARROWER), Some("note"), "{}", said.stdout);
    assert!(said.stdout.contains("says no `bits:`"), "{}", said.stdout);
}

/// A model row with no `checkpoint-precision` decides nothing either.
#[test]
fn an_unknown_checkpoint_decides_nothing_and_says_so() {
    let said = check(edited_all(
        TREE,
        &[
            ("catalog.yaml", "    checkpoint-precision: bf16\n", ""),
            (QUANTISED, WRITE, &claims("exact")),
        ],
    ));
    assert!(
        !said.told.iter().any(|(s, r)| s == "error" && r == NARROWER),
        "{}",
        said.stdout
    );
    assert_eq!(said.severity_of(NARROWER), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout.contains("says no `checkpoint-precision`"),
        "{}",
        said.stdout
    );
}
