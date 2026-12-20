//! Docs/101 §12 test 30 (§4.11e): a pool's `settings:` are written in
//! engine-neutral names (`batch.max-running`), and the engine record maps each
//! to the engine's own name (`name: --max-running`). A raw engine flag written
//! as a setting key is refused (`serving/an-engine-that-cannot`), and when the
//! record maps a neutral setting to that flag, the fix names the neutral one.
//! A value outside a setting's closed `values:` is refused too.
//!
//! The hole: `pool.settings` is a map of text, so before these checks any key loaded —
//! `--max-num-seqs: "64"` tied the deployment to one engine's flags and
//! nothing said so. Measured: every mutation here printed `OK`.
//!
//! Mutation, measured (the docs' own): accepting a raw flag — making the
//! `settings` uses skip `refuse_unlisted` — fails the first two tests;
//! dropping `neutral_name_for` fails the fix-line assertion only;
//! making `refuse_setting_values` return at once fails the third.

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";
const DEPLOYMENT: &str = "deployments/chat-split/deployment.yaml";
const CANNOT: &str = "serving/an-engine-that-cannot";

#[test]
fn neutral_names_the_record_lists_check_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `batch.max-running: "64"` → `--max-running: "64"`, the engine's
/// own flag for it.
#[test]
fn the_engines_own_flag_is_refused_and_the_neutral_name_is_offered() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "batch.max-running: \"64\"",
        "--max-running: \"64\"",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("deployment.yaml:15:"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("Write the neutral name `batch.max-running`")
            && out
                .stdout
                .contains("own name for its setting 'batch.max-running'"),
        "the fix names the neutral setting:\n{}",
        out.stdout
    );
}

/// Mutation: `batch.max-running: "64"` → `--max-num-seqs: "64"`, a flag the
/// record maps nothing to.
#[test]
fn a_flag_the_record_does_not_know_is_refused() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "batch.max-running: \"64\"",
        "--max-num-seqs: \"64\"",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'--max-num-seqs'"), "{}", out.stdout);
}

/// Mutation: `kv.layout: paged` → `kv.layout: ragged`; the record lists
/// `values: [paged, flat]`.
#[test]
fn a_value_outside_the_settings_values_is_refused() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "kv.layout: paged",
        "kv.layout: ragged",
    ));
    assert_refused(&out, CANNOT);
    assert!(
        out.stdout.contains("'ragged'") && out.stdout.contains("`flat`"),
        "{}",
        out.stdout
    );
}

// Test 30's mutation from the record's side: listing the flag itself as a
// setting key let a pool write the flag and pass. A record's setting key
// spelt like a flag, or equal to an engine's own spelling, is
// `serving/a-setting-named-like-a-flag`; and the fix for a flag a pool
// writes never says to list the flag.
//
// Mutation, measured: make `check_setting_keys` return at once and
// `a_flag_listed_as_a_record_s_setting_key_is_refused` fails; drop the flag
// arm of the fix and `a_flag_s_fix_offers_a_neutral_name` fails.

const FLAG_KEY: &str = "serving/a-setting-named-like-a-flag";
const ENGINE: &str = "engines/token-engine.yaml";

#[test]
fn a_flag_listed_as_a_record_s_setting_key_is_refused() {
    for key in ["--max-num-seqs", "--kv-layout"] {
        let out = check(edited_all(
            TREE,
            &[
                (ENGINE, "settings:\n", &format!("settings:\n  {key}:\n    source: the manual\n")),
                (DEPLOYMENT, "batch.max-running: \"64\"", &format!("{key}: \"64\"")),
            ],
        ));
        assert_refused(&out, FLAG_KEY);
    }
}

#[test]
fn a_flag_s_fix_offers_a_neutral_name() {
    let out = check(edited(TREE, DEPLOYMENT, "batch.max-running: \"64\"", "--max-num-seqs: \"64\""));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("with `name: --max-num-seqs`"), "{}", out.stdout);
    assert!(!out.stdout.contains("or add '--max-num-seqs' there"), "{}", out.stdout);
}
