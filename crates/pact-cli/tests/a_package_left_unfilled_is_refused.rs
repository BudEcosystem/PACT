//! **A package left unfilled is refused** (docs/102 §5.1, §6.2).
//!
//! A package's `fill-in:` lists the places a deployment using it must write,
//! each with the sort of value that goes there. A place is never a sentinel
//! string inside a value: it is a path, and `serving/a-package-left-unfilled`
//! refuses one the merged deployment does not write — unless its
//! `needed-when:` says it is not needed:
//!
//! - `record-lacks: verbs.resize` — needed only when the engine of the place's
//!   pool does not list `resize` under `verbs:`;
//! - `setting: spec.method` with `is: draft-model` — needed only when that
//!   pool's setting has that value;
//! - `tier-used: remote` — needed only when a kept store has that tier.
//!
//! A place that is written must hold its `type:`: a `model-name` names a row
//! of this catalogue, a `count-list` is whole numbers of at least 1, a
//! `count-range` has `at-least` no greater than `at-most`, an
//! `artefact-name`/`store-name` names a record, and so on.
//!
//! The hole, measured before: the first merge refused nothing, so a
//! deployment that left out `keeps.conversations.tiers.host.holds` loaded
//! clean, and a draft model named by a row that does not exist was taken.
//!
//! Mutation, measured: make `Bound::fill_ins` in `serving/packages.rs` return
//! at once and every `..._is_refused` test here fails; make `Bound::needed`
//! return `true` and `a_place_its_condition_does_not_need_is_not_owed` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, tree};

const TREE: &str = "serving-five-packages";
const COMPOSITE: &str = "deployments/composite/deployment.yaml";
const RULE: &str = "serving/a-package-left-unfilled";

#[test]
fn a_place_its_condition_does_not_need_is_not_owed() {
    // The engine lists `verbs.resize`, `spec.method` is `ngram`, and the
    // `tiers` fixture keeps no `remote` tier: none of the three places is
    // written, and the tree is clean.
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_place_left_out_is_refused() {
    let copy = edited(TREE, COMPOSITE, "      host: {holds: 256 GiB}\n", "");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'keeps.conversations.tiers.host.holds'"), "{}", out.stdout);
    assert!(out.stdout.contains("'tiers@1'"), "{}", out.stdout);
}

#[test]
fn a_place_needed_when_the_record_lacks_a_verb_is_refused() {
    let copy = edited(TREE, "engines/token-engine.yaml", "  resize:", "  grow:");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(
        out.stdout.contains("'pools.writers.unit.modes.degraded.parallel'"),
        "{}",
        out.stdout
    );
}

#[test]
fn a_place_needed_by_a_setting_is_refused() {
    let copy = edited(TREE, COMPOSITE, "spec.method: ngram", "spec.method: draft-model");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'pools.writers.settings.spec.draft-model'"), "{}", out.stdout);
}

#[test]
fn a_place_needed_by_a_setting_and_filled_is_clean() {
    let copy = edited(
        TREE,
        COMPOSITE,
        "spec.method: ngram",
        "spec.method: draft-model\n      spec.draft-model: chat-model-b",
    );
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn a_place_needed_by_a_tier_in_use_is_refused() {
    let copy = edited(TREE, COMPOSITE, ", store: shared-cache}", "}");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'keeps.conversations.tiers.remote.store'"), "{}", out.stdout);
}

#[test]
fn a_model_name_no_row_has_is_refused() {
    let copy = edited(
        TREE,
        COMPOSITE,
        "spec.method: ngram",
        "spec.method: draft-model\n      spec.draft-model: chat-model-z",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("no row of this catalogue is called 'chat-model-z'"), "{}", out.stdout);
}

#[test]
fn a_count_list_that_is_not_counts_is_refused() {
    let copy = edited(TREE, COMPOSITE, "\"1, 2, 4, 8\"", "\"1, two\"");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'two' is not a whole number"), "{}", out.stdout);
}

#[test]
fn a_count_range_upside_down_is_refused() {
    let copy = edited(
        TREE,
        COMPOSITE,
        "readers: {at-least: 1, at-most: 4",
        "readers: {at-least: 5, at-most: 4",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("`at-least:` (5) is above its `at-most:` (4)"), "{}", out.stdout);
}

#[test]
fn an_artefact_name_no_record_has_is_refused_once() {
    let copy = edited(TREE, COMPOSITE, "compile.cache-artefact: graphs-a", "compile.cache-artefact: graphs-z");
    let out = check(&copy);
    assert_refused(&out, RULE);
    // The relation `compatible` reads the same name, and says nothing more.
    assert_eq!(out.count("serving/a-must-hold-atom-failed"), 0, "{}", out.stdout);
}

// The fix line's example is this catalogue's own name, in the shape the place
// takes: one name for a setting, a list for `models:`; and a store or file
// the catalogue records. Followed literally it loads.
//
// Mutation, measured: return the fixed `example_of` texts from
// `Bound::example_of` and `the_example_in_the_fix_is_one_name_for_a_setting`
// fails (`[chat-model-a]`, then `schema/wrong-type` when written).

#[test]
fn the_example_in_the_fix_is_one_name_for_a_setting() {
    let copy = edited(TREE, COMPOSITE, "spec.method: ngram", "spec.method: draft-model");
    let out = check(&copy);
    assert_refused(&out, RULE);
    let line = out.stdout.lines().find(|l| l.contains("spec.draft-model` in this deployment")).unwrap_or_else(|| panic!("{}", out.stdout));
    let example = line.rsplit('`').nth(1).unwrap().to_string();
    assert!(!example.starts_with('['), "{line}");
    let filled = edited(
        TREE,
        COMPOSITE,
        "spec.method: ngram",
        &format!("spec.method: draft-model\n      spec.draft-model: {example}"),
    );
    assert_clean(&check_with(&["--deny-warnings"], &filled));
}

#[test]
fn the_example_in_the_fix_names_a_store_the_catalogue_records() {
    let copy = edited(TREE, COMPOSITE, ", store: shared-cache}", "}");
    let out = check(&copy);
    assert!(out.stdout.contains("`shared-cache`"), "{}", out.stdout);
    let copy = serving_support::edited_all(
        TREE,
        &[
            (COMPOSITE, ", store: shared-cache}", "}"),
            ("records/stores/shared-cache.yaml", "", ""),
        ],
    );
    std::fs::rename(
        std::path::Path::new(&copy).join("records/stores/shared-cache.yaml"),
        std::path::Path::new(&copy).join("records/stores/site-store.yaml"),
    )
    .unwrap();
    let out = check(&copy);
    assert!(out.stdout.contains("`site-store`"), "{}", out.stdout);
}

/// A fill-in place that is no place of a deployment, or under a pool the
/// package does not name as a role, is refused once, at the package — not at
/// every deployment that uses it.
#[test]
fn a_fill_in_place_that_names_nothing_is_refused_at_the_package() {
    for bad in ["pools.writers.bogus-field", "pools.stranger.models"] {
        let copy = edited(
            TREE,
            "packages/drafts/1/package.yaml",
            "  - {path: pools.writers.settings.spec.draft-model,",
            &format!("  - {{path: {bad}, type: model-name}}\n  - {{path: pools.writers.settings.spec.draft-model,"),
        );
        let out = check(&copy);
        assert_refused(&out, "serving/a-name-for-nothing");
        assert!(out.stdout.contains("packages/drafts/1/package.yaml:"), "{}", out.stdout);
        assert!(!out.stdout.contains(&format!("leaves '{bad}' for this deployment")), "{}", out.stdout);
    }
}
