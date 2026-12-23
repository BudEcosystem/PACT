//! **Rule 15: a part run in fewer bits than its checkpoint makes the work
//! that uses it approximate** (docs/101 §4.11a, §4.12f; docs/102 §17.10).
//!
//! A model served as parts names each one (`parts:`), and a work says which
//! it runs (`uses-part:`). A pool writes each part's number format under
//! `precision.parts.<part>`; fewer `bits:` than that part's
//! `checkpoint-precision` — or, where the part has none, the row's — make
//! the work that uses the part `approximate`, and every work after it on the
//! route. A better class written beside it is
//! `serving/a-narrower-precision-unmarked`, said instead of
//! `serving/approximate-answers-unmarked`, so one mistake draws one message.
//! A part's own format replaces `precision.weights` for the work that runs
//! it. A part key that names no part of the model is
//! `serving/a-part-the-model-does-not-have`. A model with no checkpoint
//! format decides nothing, and a note says so.
//!
//! The fixture is `tests/trees/serving-deferrals-pictures`: the prompt reader
//! and the refiner in `bf16`, as the row is published; the decoder in `fp8`,
//! as its own part is published.
//!
//! Mutations, measured on `crates/pact-loader/src/serving/answers.rs`: drop
//! the `precision.parts` branch of `Walk::precision` and
//! `an_eight_bit_refiner_under_a_better_class_is_refused`,
//! `a_part_with_no_checkpoint_of_its_own_is_held_to_the_rows` and
//! `a_part_and_its_model_with_no_checkpoint_decide_nothing_and_say_so` fail;
//! read the row's checkpoint before the part's and
//! `a_part_published_in_eight_bits_may_run_in_eight` fails (with
//! `a_parts_format_replaces_the_pools_weights` and the refiner's test, whose
//! clean side is the fixture); stop skipping
//! `weights` for a work whose part has a format and
//! `a_parts_format_replaces_the_pools_weights` fails; delete
//! `part_precisions` and `a_part_the_model_does_not_have_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-deferrals-pictures";
const DEPLOYMENT: &str = "deployments/pictures/deployment.yaml";
const UNMARKED: &str = "serving/approximate-answers-unmarked";
const NARROWER: &str = "serving/a-narrower-precision-unmarked";
const NO_SUCH_PART: &str = "serving/a-part-the-model-does-not-have";
const PAINTERS: &str = "parts: {text-encoder: bf16, denoiser: bf16}";

/// The refiner in eight bits, beside `answers: exact-up-to-numerics`.
#[test]
fn an_eight_bit_refiner_under_a_better_class_is_refused() {
    let said = check(edited(
        TREE,
        DEPLOYMENT,
        PAINTERS,
        "parts: {text-encoder: bf16, denoiser: fp8}",
    ));
    assert_refused(&said, NARROWER);
    assert_eq!(
        said.count(UNMARKED),
        0,
        "one mistake, one message:\n{}",
        said.stdout
    );
    // The refiner, and the decoder after it on the route.
    assert_eq!(said.count(NARROWER), 2, "{}", said.stdout);
    for words in [
        "runs the part `denoiser` in `fp8` (8 bits)",
        "fewer than the 16 bits of `bf16`",
        "run the part in its checkpoint's own format",
    ] {
        assert!(
            said.stdout.contains(words),
            "missing {words:?}:\n{}",
            said.stdout
        );
    }
}

/// The decoder's own checkpoint is `fp8`: running it in `fp8` narrows
/// nothing, though the row is published in `bf16`.
#[test]
fn a_part_published_in_eight_bits_may_run_in_eight() {
    // The fixture itself holds this case; held here by name.
    assert_clean(&check(serving_support::tree(TREE)));
}

/// With no checkpoint of its own, a part is held to the row's.
#[test]
fn a_part_with_no_checkpoint_of_its_own_is_held_to_the_rows() {
    let said = check(edited(
        TREE,
        "catalog.yaml",
        "        checkpoint-precision: fp8\n",
        "",
    ));
    assert_refused(&said, NARROWER);
    assert_eq!(said.count(NARROWER), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains("runs the part `decoder` in `fp8`"),
        "{}",
        said.stdout
    );
}

/// `weights:` is what a pool holds a whole model in; a part's own format
/// replaces it for the work that runs that part.
#[test]
fn a_parts_format_replaces_the_pools_weights() {
    assert_clean(&check(edited(
        TREE,
        DEPLOYMENT,
        "    precision:\n      parts: {text-encoder: bf16, denoiser: bf16}",
        "    precision:\n      weights: fp8\n      parts: {text-encoder: bf16, denoiser: bf16}",
    )));
}

/// Unclaimed, `approximate` is derived and nothing is said.
#[test]
fn an_eight_bit_part_with_no_class_written_is_clean() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (
                DEPLOYMENT,
                PAINTERS,
                "parts: {text-encoder: bf16, denoiser: fp8}",
            ),
            (DEPLOYMENT, ", answers: exact-up-to-numerics}", "}"),
            (DEPLOYMENT, ", answers: exact-up-to-numerics}", "}"),
        ],
    )));
}

/// No checkpoint format anywhere: nothing is decided, and a note says so.
#[test]
fn a_part_and_its_model_with_no_checkpoint_decide_nothing_and_say_so() {
    let said = check(edited_all(
        TREE,
        &[
            ("catalog.yaml", "    checkpoint-precision: bf16\n", ""),
            (
                DEPLOYMENT,
                PAINTERS,
                "parts: {text-encoder: bf16, denoiser: fp8}",
            ),
        ],
    ));
    assert!(said.ok, "{}", said.stdout);
    assert_eq!(said.severity_of(NARROWER), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout.contains("says no `checkpoint-precision`"),
        "{}",
        said.stdout
    );
}

/// A format for a part the model does not have decides nothing in silence:
/// refused, with the parts it has in the fix.
#[test]
fn a_part_the_model_does_not_have_is_refused() {
    let said = check(edited(
        TREE,
        DEPLOYMENT,
        PAINTERS,
        "parts: {text-encoder: bf16, denoiser: bf16, refiner: fp8}",
    ));
    assert_refused(&said, NO_SUCH_PART);
    assert!(
        said.stdout.contains("the part `refiner`"),
        "{}",
        said.stdout
    );
    assert!(said.stdout.contains("`decoder: fp8`"), "{}", said.stdout);
}
