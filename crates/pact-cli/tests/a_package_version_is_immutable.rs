//! **A package version is immutable** (docs/102 §5.1, acceptance test 3).
//!
//! A deployment pins a package by digest, as a workspace pins a bundle:
//! `uses: [{package: split, version: 1, digest: "sha256:…"}]`. The digest is
//! `pact_doc::digest` of the package document without its `fixtures:` (a
//! fixture may pin the package it belongs to, which it could not if the
//! digest covered it), so it moves with every value and never with a comment
//! or the order of keys. A package published again under the same version
//! with other contents no longer matches the pin, and
//! `serving/a-pinned-package-that-changed` refuses it, saying the digest the
//! package has now.
//!
//! The hole, measured before: `digest:` was read by nothing, so republishing
//! `split@1` with `within: [0.25, 8]` loaded clean under a pin taken of
//! `[0.25, 4]`.
//!
//! Mutation, measured: make `Bound::pin` in `serving/packages.rs` return at
//! once and `a_package_published_again_with_other_contents_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited};

const TREE: &str = "serving-five-packages";
const SPLIT: &str = "packages/split/1/package.yaml";
const RULE: &str = "serving/a-pinned-package-that-changed";

#[test]
fn a_pin_that_matches_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], serving_support::tree(TREE)));
}

#[test]
fn a_package_published_again_with_other_contents_is_refused() {
    let copy = edited(TREE, SPLIT, "within: [0.25, 4]", "within: [0.25, 8]");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'split@1' as published now has digest 'sha256:"), "{}", out.stdout);
    assert!(out.stdout.contains("deployments/composite/deployment.yaml:"), "{}", out.stdout);
}

#[test]
fn a_comment_or_a_fixture_does_not_move_the_digest() {
    let copy = edited(TREE, SPLIT, "roles: [readers, writers]", "# who plays what\nroles: [readers, writers]");
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    let copy = edited(
        TREE,
        "packages/split/1/fixtures/alone/deployment.yaml",
        "front: {at-least: 1, at-most: 2",
        "front: {at-least: 1, at-most: 3",
    );
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

// An unpinned use would take a republished version in silence, so a
// deployment owes a pin: `serving/a-package-used-without-a-pin`. A package
// fixture is checked with its package and owes none (every fixture of the
// tree pins nothing and checks clean above).
//
// Mutation, measured: in `Bound::pin`, return at once when `digest:` is
// missing, and `a_use_with_no_pin_is_refused_and_told_the_digest` fails.

const UNPINNED: &str = "serving/a-package-used-without-a-pin";

#[test]
fn a_use_with_no_pin_is_refused_and_told_the_digest() {
    let tree = serving_support::tree(TREE);
    let text = std::fs::read_to_string(tree.join("deployments/composite/deployment.yaml")).unwrap();
    let line = text.lines().find(|l| l.contains("package: split")).unwrap();
    let start = line.find("digest: \"").unwrap();
    let end = start + line[start..].find("\", ").unwrap() + 3;
    let pinned = &line[start..end];
    let copy = edited(TREE, "deployments/composite/deployment.yaml", pinned, "");
    let out = check(&copy);
    assert_refused(&out, UNPINNED);
    assert_eq!(out.count(UNPINNED), 1, "{}", out.stdout);
    let digest = &pinned["digest: ".len()..pinned.len() - 2];
    assert!(out.stdout.contains(&format!("Add `digest: {digest}`")), "{}", out.stdout);
}
