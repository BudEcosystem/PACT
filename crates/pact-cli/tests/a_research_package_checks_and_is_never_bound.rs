//! **A research package checks, and is never bound** (docs/101 §4.8,
//! docs/102 §5.1, acceptance test 40).
//!
//! `status: research` marks an arrangement only a paper describes. Its
//! package is held to every rule a released one is — its fixture merges,
//! fills its places and keeps its relations — and a catalogue row served by
//! a deployment that uses it is reported, as a note, as one no agent's call
//! reaches (`serving/a-research-deployment-is-never-bound`, said by the rows
//! check). A note fails nothing: the catalogue loads.
//!
//! The hole, measured before: `status:` was read by nothing, so a row served
//! by a research arrangement looked bindable.
//!
//! Mutation, measured: write `status: released` on the package (bind it with
//! no engine that runs it) and `a_row_served_by_it_is_noted_as_never_bound`
//! fails — nothing is said.

mod serving_support;

use serving_support::{assert_refused, check, check_with, edited, tree};

const TREE: &str = "serving-research-package";
const NOTE: &str = "serving/a-research-deployment-is-never-bound";

#[test]
fn the_package_and_its_fixture_check_like_any_other() {
    let out = check_with(&["--deny-warnings"], tree(TREE));
    assert!(out.ok, "{}", out.stdout);
    let others: Vec<_> = out.told.iter().filter(|(_, r)| r != NOTE).collect();
    assert!(others.is_empty(), "{}", out.stdout);
}

#[test]
fn a_row_served_by_it_is_noted_as_never_bound() {
    let out = check(tree(TREE));
    assert_eq!(out.count(NOTE), 1, "{}", out.stdout);
    assert_eq!(out.severity_of(NOTE), Some("note"));
    assert!(out.stdout.contains("'layer-split@1'"), "{}", out.stdout);
}

#[test]
fn a_released_package_is_not_noted() {
    let copy = edited(TREE, "packages/layer-split/1/package.yaml", "status: research", "status: released");
    assert_eq!(check(&copy).count(NOTE), 0);
}

#[test]
fn a_research_package_is_still_held_to_its_relations() {
    let copy = edited(
        TREE,
        "packages/layer-split/1/package.yaml",
        "runs-on: {keep-together: {level: node",
        "runs-on: {keep-together: {level: rack",
    );
    assert_refused(&check(&copy), "serving/a-must-hold-atom-failed");
}
