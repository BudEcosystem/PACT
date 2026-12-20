//! **A cache shared across tenants says why** (docs/101 §4.11k, acceptance 26).
//!
//! A kept store says whose requests may never read each other's entries:
//! `kept-apart-by: tenant` (the default), `project`, `caller`, or `nothing`.
//! A cache shared across everyone is a timing side channel — from how fast a
//! request is answered, one tenant can tell what another asked — so
//! `nothing` is a warning, `serving/a-cache-shared-across-tenants`, until a
//! `because:` says why sharing is safe here. A warning, not a refusal, as
//! docs/101 §8.1 says: a `needed-when:` attribute in the schema would have
//! made it an error, so the rule is Rust.
//!
//! The hole, measured before: `kept-apart-by: nothing` loaded silently.
//!
//! Mutation (docs/101 test 26: "let `kept-apart-by: nothing` load silently"),
//! measured: drop the `kept_apart_by(k) == "nothing"` test in
//! `serving/topology.rs` and `a_cache_shared_across_everyone_is_a_warning`
//! fails.

mod serving_support;

use serving_support::{assert_clean, check, check_with, edited};

const TREE: &str = "serving-split";
const SPLIT: &str = "deployments/split/deployment.yaml";
const RULE: &str = "serving/a-cache-shared-across-tenants";

#[test]
fn a_cache_shared_across_everyone_is_a_warning() {
    let changed = edited(
        TREE,
        SPLIT,
        "    kept-apart-by: tenant\n",
        "    kept-apart-by: nothing\n",
    );
    let said = check(&changed);
    assert!(said.ok, "a warning, not a refusal:\n{}", said.stdout);
    assert_eq!(said.severity_of(RULE), Some("warning"), "{}", said.stdout);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(said.stdout.contains("Write `because:`"), "{}", said.stdout);
    assert!(!check_with(&["--deny-warnings"], &changed).ok);
}

#[test]
fn a_cache_shared_across_everyone_with_a_reason_is_clean() {
    assert_clean(&check_with(
        &["--deny-warnings"],
        edited(
            TREE,
            SPLIT,
            "    kept-apart-by: tenant\n",
            "    kept-apart-by: nothing\n    because: every conversation here is about public documentation\n",
        ),
    ));
}

#[test]
fn a_cache_kept_apart_by_anything_else_says_nothing() {
    for by in ["project", "caller"] {
        assert_clean(&check(edited(
            TREE,
            SPLIT,
            "    kept-apart-by: tenant\n",
            &format!("    kept-apart-by: {by}\n"),
        )));
    }
    // Left out, it is kept apart by tenant.
    assert_clean(&check(edited(
        TREE,
        SPLIT,
        "    kept-apart-by: tenant\n",
        "",
    )));
}
