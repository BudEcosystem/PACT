//! **Rule 15: a setting below the model's own fact makes answers
//! approximate** (docs/101 §8.1 rule 15; docs/102 §17.10).
//!
//! An engine's setting token may say the model fact a value may not fall
//! below without changing the answer: `lossy-below: model.steps`. A pool that
//! writes the setting below that fact of the model row it runs — eight
//! sampling steps for a model whose row records `facts.steps: 30` — makes the
//! work `approximate`, and every work after it on the route. Writing a better
//! class beside it is `serving/approximate-answers-unmarked`, naming the
//! setting, the value, the fact and the record. A fact the row does not
//! record, or a value that is not a number, decides nothing and a note says
//! so; a baseline record's refusal is a note.
//!
//! The fixture is `tests/trees/serving-deferrals-pictures`: a picture model
//! in three parts, its refiner run at the row's thirty steps.
//!
//! Mutation, measured: delete the call to `Walk::below_model` in
//! `Walk::settings` (`crates/pact-loader/src/serving/answers.rs`) and five
//! tests fail: `eight_steps_under_a_better_class_are_refused`,
//! `the_work_after_it_on_the_route_is_held_down_too`,
//! `a_fact_the_row_does_not_record_decides_nothing_and_says_so`,
//! `a_value_that_is_not_a_number_decides_nothing_and_says_so` and
//! `a_baseline_record_reports_and_does_not_refuse`. Compare with `<=` in
//! place of `<` and `the_fixture_is_clean` and
//! `the_models_own_step_count_is_not_below_it` fail. Drop the `lossy-below:`
//! reference check from `check_references`
//! (`crates/pact-loader/src/serving/records.rs`) and
//! `a_floor_that_names_no_model_fact_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all, tree};

const TREE: &str = "serving-deferrals-pictures";
const DEPLOYMENT: &str = "deployments/pictures/deployment.yaml";
const ENGINE: &str = "engines/picture-engine.yaml";
const UNMARKED: &str = "serving/approximate-answers-unmarked";
const NARROWER: &str = "serving/a-narrower-precision-unmarked";
const STEPS: &str = "sampling.steps: \"30\"";

fn steps(n: &str) -> String {
    format!("sampling.steps: \"{n}\"")
}

/// The fixture: thirty steps, each part in its checkpoint's format.
#[test]
fn the_fixture_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Eight steps beside `answers: exact-up-to-numerics` on the refining work.
#[test]
fn eight_steps_under_a_better_class_are_refused() {
    let said = check(edited(TREE, DEPLOYMENT, STEPS, &steps("8")));
    assert_refused(&said, UNMARKED);
    assert_eq!(said.count(NARROWER), 0, "{}", said.stdout);
    for words in [
        "pool `painters` sets `sampling.steps` to `8`",
        "below the `steps: 30` the model `picture-model-a` records",
        "`lossy-below: model.steps`",
        "engines/picture-engine.yaml",
    ] {
        assert!(
            said.stdout.contains(words),
            "missing {words:?}:\n{}",
            said.stdout
        );
    }
}

/// The decoder runs after the refiner: its answers are no better.
#[test]
fn the_work_after_it_on_the_route_is_held_down_too() {
    let said = check(edited(TREE, DEPLOYMENT, STEPS, &steps("8")));
    assert_eq!(said.count(UNMARKED), 2, "{}", said.stdout);
    assert!(
        said.stdout.contains("`decode-image` in the deployment"),
        "{}",
        said.stdout
    );
}

/// The row's own step count, or more, is not below it.
#[test]
fn the_models_own_step_count_is_not_below_it() {
    assert_clean(&check(edited(TREE, DEPLOYMENT, STEPS, &steps("30"))));
    assert_clean(&check(edited(TREE, DEPLOYMENT, STEPS, &steps("50"))));
}

/// Unclaimed, `approximate` is derived and nothing is said.
#[test]
fn below_it_with_no_class_written_is_clean() {
    let said = check(edited_all(
        TREE,
        &[
            (DEPLOYMENT, STEPS, &steps("8")),
            (DEPLOYMENT, ", answers: exact-up-to-numerics}", "}"),
            (DEPLOYMENT, ", answers: exact-up-to-numerics}", "}"),
        ],
    ));
    assert_clean(&said);
}

/// A row that records no step count decides nothing: the claim stands and a
/// note says which fact was missing.
#[test]
fn a_fact_the_row_does_not_record_decides_nothing_and_says_so() {
    let said = check(edited_all(
        TREE,
        &[
            ("catalog.yaml", "    facts:\n      steps: \"30\"\n", ""),
            (DEPLOYMENT, STEPS, &steps("8")),
        ],
    ));
    assert!(said.ok, "{}", said.stdout);
    assert_eq!(said.severity_of(UNMARKED), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout
            .contains("the model `picture-model-a` records no `steps`"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("facts: {steps:"),
        "the fix is typeable:\n{}",
        said.stdout
    );
}

/// A value that is not a number decides nothing either.
#[test]
fn a_value_that_is_not_a_number_decides_nothing_and_says_so() {
    let said = check(edited(TREE, DEPLOYMENT, STEPS, "sampling.steps: few"));
    assert!(said.ok, "{}", said.stdout);
    assert_eq!(said.severity_of(UNMARKED), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout.contains("which is not a number"),
        "{}",
        said.stdout
    );
}

/// A baseline record decides nothing: the refusal arrives as a note.
#[test]
fn a_baseline_record_reports_and_does_not_refuse() {
    let said = check(edited_all(
        TREE,
        &[
            (ENGINE, "record-basis: exact", "record-basis: baseline"),
            (DEPLOYMENT, STEPS, &steps("8")),
        ],
    ));
    assert!(said.ok, "{}", said.stdout);
    assert!(said.count(UNMARKED) >= 1, "{}", said.stdout);
    assert!(
        said.told
            .iter()
            .filter(|(_, r)| r == UNMARKED)
            .all(|(s, _)| s == "note"),
        "{}",
        said.stdout
    );
}

/// A `lossy-below:` that names no fact of the model would hold nothing to
/// anything: refused where the record writes it.
#[test]
fn a_floor_that_names_no_model_fact_is_refused() {
    let said = check(edited(
        TREE,
        ENGINE,
        "lossy-below: model.steps",
        "lossy-below: steps",
    ));
    assert_refused(&said, "serving/a-capability-reference-that-does-not-read");
    assert!(said.stdout.contains("`model.steps`"), "{}", said.stdout);
}
