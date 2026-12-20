//! Docs/102 §4.5: a version range is one structured type
//! (`{engine | platform | plugin: <name>, range}`), and a plugin extends an
//! engine only inside the range it names. `range:` reads one way, as the
//! `versions:` rows of `spec/serving-fit.yaml` say; a range that does not read
//! is `serving/a-version-range-that-does-not-read`, refused where it is
//! written, and decides nothing else.
//!
//! The hole: before these checks a plugin record's `versions:` was read by nothing, so a
//! plugin built for another build of the engine lent its capabilities to every
//! build, and `range: ~1.0` loaded clean. Measured: the `>=1.1` and `~1.0`
//! mutations printed `OK`.
//!
//! Mutation, measured: making `installed` ignore `versions:` fails
//! `a_plugin_outside_its_range_is_not_installed`; making `read_range` accept a
//! leading `~` fails `an_unreadable_range_is_refused_and_decides_nothing`
//! (and the unit test that holds the reader to every row).

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";
const PLUGIN: &str = "records/engine-plugins/lookahead.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const RANGE: &str = "serving/a-version-range-that-does-not-read";
const CANNOT: &str = "serving/an-engine-that-cannot";

/// The fixture: the plugin says `range: ">=1.0"`, the engine is build `1.0`,
/// and `readers` sets the plugin's `lookahead.depth`.
#[test]
fn a_plugin_inside_its_range_is_installed() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: the plugin's `range: ">=1.0"` → `">=1.1"`.
#[test]
fn a_plugin_outside_its_range_is_not_installed() {
    let out = check(edited(TREE, PLUGIN, "range: \">=1.0\"", "range: \">=1.1\""));
    assert_refused(&out, CANNOT);
    assert_eq!(out.count(RANGE), 0, "{}", out.stdout);
    assert!(out.stdout.contains("'lookahead.depth'"), "{}", out.stdout);
}

/// Mutation: the plugin's `range: ">=1.0"` → `"~1.0"`.
#[test]
fn an_unreadable_range_is_refused_and_decides_nothing() {
    let out = check(edited(TREE, PLUGIN, "range: \">=1.0\"", "range: \"~1.0\""));
    assert_refused(&out, RANGE);
    assert_eq!(out.count(RANGE), 1, "{}", out.stdout);
    assert_eq!(
        out.count(CANNOT),
        0,
        "one mistake, one message:\n{}",
        out.stdout
    );
    assert!(out.stdout.contains("lookahead.yaml:"), "{}", out.stdout);
}

/// Mutation: the engine's `build: {version: "1.0"}` → `"1.0 at 60bd6dd2"`,
/// which the plugin's range is held against.
#[test]
fn a_build_a_range_is_held_against_reads_as_a_version() {
    let out = check(edited(
        TREE,
        ENGINE,
        "build: {version: \"1.0\"}",
        "build: {version: \"1.0 at 60bd6dd2\"}",
    ));
    assert_refused(&out, RANGE);
    assert!(out.stdout.contains("token-engine.yaml:"), "{}", out.stdout);
}

/// Mutation: the engine's own setting `kv.layout`, which `writers` sets,
/// holds only from build `1.1`.
#[test]
fn a_token_outside_its_own_versions_is_not_there() {
    let out = check(edited(
        TREE,
        ENGINE,
        "    name: --kv-layout\n",
        "    name: --kv-layout\n    versions: [{engine: token-engine, range: \">=1.1\"}]\n",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'kv.layout'"), "{}", out.stdout);
}

/// Mutation: the plugin's range names `token-engin`, which no engine is.
#[test]
fn a_range_of_an_engine_that_does_not_exist_is_a_name_for_nothing() {
    let out = check(edited(
        TREE,
        PLUGIN,
        "engine: token-engine",
        "engine: token-engin",
    ));
    assert_refused(&out, "serving/a-name-for-nothing");
    assert!(out.stdout.contains("lookahead.yaml:"), "{}", out.stdout);
}
