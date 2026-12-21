//! **Two version ranges for one engine are compared** (docs/102 §4.5; the
//! review of phases 0–1, finding 28).
//!
//! A `versions:` (or `platforms:`) list holds one range per engine, plugin or
//! platform. Two entries for one of them are refused under
//! `serving/two-version-ranges-for-one-build`, at the second, with the first
//! as related:
//!
//! - overlapping, they say one build twice, and the fix writes the one range
//!   that admits what either does;
//! - apart, they contradict each other (both admit nothing; either says two
//!   things one source cannot back), and the fix keeps the documented one.
//!
//! A plugin's token whose range for an engine admits no build the plugin's
//! own range for that engine admits is never there, and is refused under the
//! same rule. Entries for two different engines are not compared.
//!
//! The fixture is `tests/trees/serving-records`: the plugin `lookahead` is
//! for `token-engine` `>=1.0`.
//!
//! Mutations, measured on `crates/pact-loader/src/serving/records.rs`: delete
//! the call to `check_range_pairs` and every refusal here fails; compare only
//! when the ranges meet and `two_ranges_apart_contradict_each_other` fails;
//! group by engine kind only (not by name) and
//! `ranges_for_two_engines_are_not_compared` fails; drop the plugin-token
//! half and `a_token_range_outside_its_plugins_range_is_never_there` fails.
//! On `capability.rs`: make `Range::joined` take the tighter bounds and
//! `two_overlapping_ranges_are_one_range_said_twice` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited};

const TREE: &str = "serving-records";
const PLUGIN: &str = "records/engine-plugins/lookahead.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const RULE: &str = "serving/two-version-ranges-for-one-build";
const ONE: &str = "  - {engine: token-engine, range: \">=1.0\"}\n";

fn two(second: &str) -> String {
    format!("{ONE}  - {second}\n")
}

#[test]
fn two_overlapping_ranges_are_one_range_said_twice() {
    let said = check(edited(
        TREE,
        PLUGIN,
        ONE,
        &two("{engine: token-engine, range: \">=0.9,<1.5\"}"),
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    for words in [
        "lists two ranges for the engine 'token-engine' in its `versions:`, `>=1.0` and `>=0.9,<1.5`, and they overlap",
        "`range: \">=0.9\"` admits every build either does",
        "lookahead.yaml:5",
    ] {
        assert!(
            said.stdout.contains(words),
            "missing {words:?}:\n{}",
            said.stdout
        );
    }
}

#[test]
fn two_ranges_apart_contradict_each_other() {
    let said = check(edited(
        TREE,
        PLUGIN,
        "range: \">=1.0\"}\n",
        "range: \">=1.0,<1.2\"}\n  - {engine: token-engine, range: \">=2.0\"}\n",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("and no build is in both"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains(
            "Keep the one range for the engine 'token-engine' that the `source:` documents"
        ),
        "{}",
        said.stdout
    );
}

/// Two entries on one token are compared as the record's are.
#[test]
fn two_ranges_on_one_token_are_compared() {
    let said = check(edited(
        TREE,
        ENGINE,
        "    name: --max-running\n",
        "    name: --max-running\n    versions:\n      - {engine: token-engine, range: \">=1.0\"}\n      - {engine: token-engine, range: \"==1.0\"}\n",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("`versions:` of 'settings.batch.max-running'"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("`range: \">=1.0\"`"),
        "{}",
        said.stdout
    );
}

/// One range per engine: two engines are two subjects.
#[test]
fn ranges_for_two_engines_are_not_compared() {
    let said = check(edited(
        TREE,
        PLUGIN,
        ONE,
        &two("{engine: other-engine, range: \"<0.5\"}"),
    ));
    assert_eq!(said.count(RULE), 0, "{}", said.stdout);
}

/// The plugin is installed into `>=1.0`; its token says `<1.0`: never there.
#[test]
fn a_token_range_outside_its_plugins_range_is_never_there() {
    let said = check(edited(
        TREE,
        PLUGIN,
        "      source: the plugin's readme, settings\n",
        "      source: the plugin's readme, settings\n      versions: [{engine: token-engine, range: \"<1.0\"}]\n",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("'settings.lookahead.depth' in the plugin record 'lookahead' holds only for the engine 'token-engine' `<1.0`, and the plugin is installed only into 'token-engine' `>=1.0`"),
        "{}",
        said.stdout
    );
}

/// A token range inside its plugin's is clean.
#[test]
fn a_token_range_inside_its_plugins_range_is_clean() {
    assert_clean(&check(edited(
        TREE,
        PLUGIN,
        "      source: the plugin's readme, settings\n",
        "      source: the plugin's readme, settings\n      versions: [{engine: token-engine, range: \">=1.0,<2.0\"}]\n",
    )));
}
