//! **A work runs a part its model has** (docs/101 §4.12f, §9).
//!
//! A model served as several pieces — a text encoder, a denoiser, a decoder —
//! names them once, under `parts:` on its row, and a deployment's work says
//! which piece it runs with `uses-part:`. The model is the work's own
//! `model:`, or else the one model of the pools that run it. A part the row
//! does not name — misspelt, or on a model served whole — is refused where it
//! is written: `serving/a-part-the-model-does-not-have`. `names:` cannot say
//! it: the parts are found by the VALUE of another line.
//!
//! The hole, measured before: `rows::check` was empty, and `uses-part:
//! denoser` on `paint-one` loaded clean, so a unit would be sized by a part
//! that does not exist.
//!
//! Mutation, measured: make `rows::parts` return at its first line and the
//! three `…_is_refused` tests fail (each check passes). Make `model_of` ignore
//! `work.model` and every test here still passes, because the pool that runs
//! `decode-image` names the same one model; the work's own `model:` is held by
//! the unit test `a_work_runs_the_one_model_its_pools_name` in
//! `serving/rows.rs`, which that mutation fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check_with, edited, tree};

const TREE: &str = "serving-rows";
const NO_SUCH_PART: &str = "serving/a-part-the-model-does-not-have";

fn refused_once(path: &str) -> String {
    let said = check_with(&[], path);
    assert_refused(&said, NO_SUCH_PART);
    assert_eq!(said.count(NO_SUCH_PART), 1, "{}", said.stdout);
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
    said.stdout
}

#[test]
fn an_image_model_made_of_three_parts_checks_clean() {
    let catalogue = std::fs::read_to_string(tree(TREE).join("catalog.yaml")).unwrap();
    assert!(catalogue.contains("kind: image-generation"));
    for part in ["text-encoder:", "denoiser:", "decoder:"] {
        assert!(catalogue.contains(part), "{part}");
    }
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_misspelt_part_is_refused_with_the_part_it_meant() {
    let path = edited(
        TREE,
        "deployments/paint-one/deployment.yaml",
        "uses-part: denoiser",
        "uses-part: denoser",
    );
    let said = refused_once(&path);
    assert!(said.contains("`uses-part: denoiser`"), "{said}");
}

#[test]
fn a_misspelt_part_on_a_work_naming_its_model_is_refused() {
    let path = edited(
        TREE,
        "deployments/paint-one/deployment.yaml",
        "uses-part: decoder",
        "uses-part: vae",
    );
    refused_once(&path);
}

#[test]
fn a_part_of_a_model_served_whole_is_refused() {
    let path = edited(
        TREE,
        "deployments/chat-one/deployment.yaml",
        "hands-on-every: request}",
        "hands-on-every: request, uses-part: encoder}",
    );
    let said = refused_once(&path);
    assert!(said.contains("served whole"), "{said}");
}
