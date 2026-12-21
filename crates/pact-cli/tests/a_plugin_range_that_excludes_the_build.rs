//! **A plugin whose range excludes the build is reported as exactly that**
//! (docs/102 §4.5; the review of phases 0–1, finding 28).
//!
//! A plugin record extends an engine only inside the `versions:` range it
//! names, and a token only inside its own. When a name a pool writes is not
//! there because a range shuts it out, `serving/an-engine-that-cannot` says so
//! — which record, which range, of what, and the build it does not admit —
//! and its fix is to run a build inside the range or widen the range with a
//! source. Before, the same mistake read as a name nobody lists, and its fix
//! sent the author to add a name that was already there.
//!
//! The fixture is `tests/trees/serving-records`: the engine is build `1.0`,
//! the plugin `lookahead` is for `>=1.0`, and the pool `readers` sets its
//! `lookahead.depth`.
//!
//! Mutation, measured: in `refuse_unlisted`
//! (`crates/pact-loader/src/serving/records.rs`) skip the branch on
//! `capability::excluded` and `a_plugin_not_installed_into_this_build_says_so`,
//! `a_plugin_token_outside_its_own_range_says_so`,
//! `an_engine_token_outside_its_own_range_says_so` and
//! `a_baseline_engine_reports_the_range_and_does_not_refuse` fail; make
//! `excluded` answer for a name no entry lists and
//! `a_name_nobody_lists_is_still_a_missing_name` fails.

mod serving_support;

use serving_support::{assert_refused, check, edited, edited_all};

const TREE: &str = "serving-records";
const PLUGIN: &str = "records/engine-plugins/lookahead.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const DEPLOYMENT: &str = "deployments/chat-split/deployment.yaml";
const CANNOT: &str = "serving/an-engine-that-cannot";
const MISSING: &str = "lists no setting of that name";

/// The plugin is for `>=1.1`; the engine is build `1.0`.
#[test]
fn a_plugin_not_installed_into_this_build_says_so() {
    let said = check(edited(TREE, PLUGIN, "range: \">=1.0\"", "range: \">=1.1\""));
    assert_refused(&said, CANNOT);
    assert_eq!(said.count(CANNOT), 1, "{}", said.stdout);
    for words in [
        "The pool sets 'lookahead.depth'",
        "the plugin 'lookahead' lists that setting, and is installed only into the engine 'token-engine' `>=1.1`",
        "The engine 'token-engine' is at build '1.0', which that range does not admit",
        "Run the engine 'token-engine' at a build inside `>=1.1`",
        "widen the range to admit it",
        "lookahead.yaml:4",
    ] {
        assert!(
            said.stdout.contains(words),
            "missing {words:?}:\n{}",
            said.stdout
        );
    }
    assert!(
        !said.stdout.contains(MISSING),
        "not a missing name:\n{}",
        said.stdout
    );
}

/// The plugin is installed, and its token's own range leaves the build out.
#[test]
fn a_plugin_token_outside_its_own_range_says_so() {
    let said = check(edited(
        TREE,
        PLUGIN,
        "      source: the plugin's readme, settings\n",
        "      source: the plugin's readme, settings\n      versions: [{engine: token-engine, range: \">=1.2\"}]\n",
    ));
    assert_refused(&said, CANNOT);
    assert!(
        said.stdout.contains(
            "the plugin 'lookahead' lists that setting only for the engine 'token-engine' `>=1.2`"
        ),
        "{}",
        said.stdout
    );
    assert!(said.stdout.contains("is at build '1.0'"), "{}", said.stdout);
    assert!(!said.stdout.contains(MISSING), "{}", said.stdout);
}

/// The engine's own token, written for builds before this one.
#[test]
fn an_engine_token_outside_its_own_range_says_so() {
    let said = check(edited(
        TREE,
        ENGINE,
        "    name: --max-running\n",
        "    name: --max-running\n    versions: [{engine: token-engine, range: \"<1.0\"}]\n",
    ));
    assert_refused(&said, CANNOT);
    assert!(
        said.stdout.contains(
            "'token-engine' itself lists that setting only for the engine 'token-engine' `<1.0`"
        ),
        "{}",
        said.stdout
    );
    assert!(!said.stdout.contains(MISSING), "{}", said.stdout);
}

/// A name no record lists at any build is still a missing name.
#[test]
fn a_name_nobody_lists_is_still_a_missing_name() {
    let said = check(edited(
        TREE,
        DEPLOYMENT,
        "lookahead.depth: \"4\"",
        "lookahead.width: \"4\"",
    ));
    assert_refused(&said, CANNOT);
    assert!(said.stdout.contains(MISSING), "{}", said.stdout);
    assert!(
        !said.stdout.contains("which that range does not admit"),
        "{}",
        said.stdout
    );
}

/// A baseline engine record decides nothing: the range is reported in a note.
#[test]
fn a_baseline_engine_reports_the_range_and_does_not_refuse() {
    let said = check(edited_all(
        TREE,
        &[
            (PLUGIN, "range: \">=1.0\"", "range: \">=1.1\""),
            (ENGINE, "record-basis: exact", "record-basis: baseline"),
        ],
    ));
    assert_eq!(said.severity_of(CANNOT), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout.contains("which that range does not admit"),
        "{}",
        said.stdout
    );
}
