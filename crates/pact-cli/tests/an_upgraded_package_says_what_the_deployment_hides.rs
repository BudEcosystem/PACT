//! **An upgraded package says what the deployment hides** (docs/102 §5.2
//! step 5).
//!
//! `graphs@1` leaves `compile.graphs` for the deployment to fill in; `graphs@2`
//! sets it itself. A deployment written against `@1` writes it, and moving
//! its pin to `@2` must not stop it checking: when the catalogue also holds
//! the version before the one used, a key the used version sets and the
//! previous did not, written by the deployment, draws the warning
//! `serving/a-package-field-masked-by-the-deployment` instead of the
//! outside-fill-in error, and the deployment's value stands. Without the
//! previous version in the catalogue there is nothing to compare, and the
//! write is the error it always is.
//!
//! The hole, measured before: nothing compared versions, so an upgrade either
//! went unremarked (the first merge) or would have refused every
//! deployment that set a key itself before the package began to.
//!
//! Mutation, measured: drop the `previous` branch of `Merge::overwrite` in
//! `serving/resolve.rs` and `moving_the_pin_warns_once_per_hidden_key` and
//! `the_deployments_value_stands` fail — two
//! `serving/a-package-field-written-outside-fill-in` errors instead.

mod serving_support;

use serving_support::{assert_refused, check, check_with, copy_tree, fresh, pact, tree};

const TREE: &str = "serving-five-packages";
const COMPOSITE: &str = "deployments/composite/deployment.yaml";
const WARN: &str = "serving/a-package-field-masked-by-the-deployment";

/// The fixture with the composite pinned to `graphs@2`, and without `@1`
/// when `keep_first` is false.
fn upgraded(keep_first: bool) -> String {
    let dst = fresh("upgrade");
    copy_tree(&tree(TREE), &dst);
    let d = dst.join(COMPOSITE);
    let text = std::fs::read_to_string(&d).unwrap();
    let from = "{package: graphs, version: 1";
    assert!(text.contains(from));
    std::fs::write(&d, text.replacen(from, "{package: graphs, version: 2", 1)).unwrap();
    if !keep_first {
        std::fs::remove_dir_all(dst.join("packages/graphs/1")).unwrap();
    }
    // The pin moves with the version: what is measured is the warning.
    serving_support::repinned(&dst.to_string_lossy())
}

#[test]
fn moving_the_pin_warns_once_per_hidden_key() {
    let copy = upgraded(true);
    let out = check(&copy);
    assert!(out.ok, "a warning fails nothing:\n{}", out.stdout);
    assert_eq!(out.count(WARN), 2, "one per pool the role binds:\n{}", out.stdout);
    assert_eq!(out.severity_of(WARN), Some("warning"));
    assert_eq!(out.count("serving/a-package-field-written-outside-fill-in"), 0);
    assert!(out.stdout.contains("'graphs@2' sets and 'graphs@1' did not"), "{}", out.stdout);
    assert!(!check_with(&["--deny-warnings"], &copy).ok);
}

#[test]
fn the_deployments_value_stands() {
    let copy = upgraded(true);
    let text = std::fs::read_to_string(std::path::Path::new(&copy).join(COMPOSITE)).unwrap();
    let edited = text.replacen("      compile.graphs: full\n", "      compile.graphs: none\n", 1);
    std::fs::write(std::path::Path::new(&copy).join(COMPOSITE), edited).unwrap();
    let out = pact().args(["show", &copy]).output().unwrap();
    let shown: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        shown["deployments"]["composite"]["pools"]["readers"]["settings"]["compile.graphs"],
        "none"
    );
}

#[test]
fn without_the_previous_version_the_write_is_refused() {
    let out = check(upgraded(false));
    assert_refused(&out, "serving/a-package-field-written-outside-fill-in");
    assert_eq!(out.count(WARN), 0, "{}", out.stdout);
}
