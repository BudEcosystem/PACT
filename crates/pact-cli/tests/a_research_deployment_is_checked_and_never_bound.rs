//! **A research deployment is checked, and never bound** (docs/101 §4.8,
//! acceptance 17; docs/102 §5.1, test 40).
//!
//! An engine record of `kind: research`, or a package of `status: research`,
//! describes something no public build does yet. A deployment that runs on one
//! is checked like any other — every rule holds of it — and no agent is ever
//! bound to a model through it. The catalogue is not wrong to hold it, so the
//! row that names it draws a note, `serving/a-research-deployment-is-never-bound`,
//! and the check still exits 0.
//!
//! The hole, measured before: `rows::check` was empty, and a row served by a
//! deployment on a `kind: research` engine loaded clean with nothing said,
//! indistinguishable from one an agent could be bound to.
//!
//! Mutation, measured: make `never_bound` answer `false` for `research` and
//! the two `…_is_noted` tests fail (no note). Make `rows::research` push an
//! error instead of a note and the same two fail (the check exits 1).

mod serving_support;

use serving_support::{assert_clean, assert_refused, check_with, edited, edited_all, tree};

const TREE: &str = "serving-research-rows";
const RESEARCH: &str = "serving/a-research-deployment-is-never-bound";

/// The check passed, every diagnostic is a note, and `n` of them are this rule.
fn noted(path: &str, n: usize) {
    let said = check_with(&["--deny-warnings"], path);
    assert!(said.ok, "a research deployment still checks:\n{}", said.stdout);
    assert_eq!(said.count(RESEARCH), n, "{}", said.stdout);
    assert_eq!(said.severity_of(RESEARCH), Some("note"), "{}", said.stdout);
    assert!(
        said.told.iter().all(|(s, _)| s == "note"),
        "nothing but notes:\n{}",
        said.stdout
    );
}

#[test]
fn a_tree_of_released_engines_and_packages_says_nothing() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_row_on_a_research_package_is_noted() {
    let path = edited(
        TREE,
        "packages/follow-the-queue/1/package.yaml",
        "status: released",
        "status: research",
    );
    // The package changed, so its pin moves with it.
    let path = serving_support::repinned(&path);
    // chat-one uses the package; chat-pd does not.
    noted(&path, 1);
}

#[test]
fn a_row_on_a_research_engine_is_noted() {
    let path = edited(TREE, "engines/token-engine.yaml", "kind: released", "kind: research");
    // Both deployments run on the engine, and the row names both.
    noted(&path, 2);
}

#[test]
fn a_service_engine_is_bound_like_a_released_one() {
    let path = edited(TREE, "engines/token-engine.yaml", "kind: released", "kind: service");
    assert_clean(&check_with(&["--deny-warnings"], &path));
}

#[test]
fn a_research_deployment_is_still_held_to_every_rule() {
    let path = edited_all(
        TREE,
        &[
            ("engines/token-engine.yaml", "kind: released", "kind: research"),
            ("deployments/chat-one/deployment.yaml", "cluster: site-a", "cluster: site-z"),
        ],
    );
    let said = check_with(&[], &path);
    assert_refused(&said, "schema/no-such-name");
}
