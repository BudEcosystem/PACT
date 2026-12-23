//! **A deployment writes only what a package leaves open** (docs/102 §5.2
//! step 4, acceptance test 4's mutation).
//!
//! The deployment merges last. It may write a package's `fill-in:` places,
//! the paths a package's `decided:` names, and keys no package sets. Any
//! other key a package sets, written again — with another value, the same
//! value, or nothing (`~`) — is `serving/a-package-field-written-outside-fill-in`,
//! and the package's value stands: a deployment never nulls a package's key.
//!
//! The `uses:` line itself is held too: every role of the package bound, only
//! the package's roles bound, and a version the catalogue holds — otherwise
//! `serving/a-name-for-nothing`. A role may be bound to several pools
//! (`graphs`' `target: [readers, writers]` in the composite) or to a work
//! (`last-word`'s `answering: write-output` in its fixture).
//!
//! The hole, measured before: the first merge took the deployment's
//! line over any package's, so `pools.writers.runs` written in the
//! deployment replaced `split`'s and loaded clean; an unbound role left a
//! pool named after the role in the merged document.
//!
//! Mutation, measured: make `Merge::is_open` in `serving/resolve.rs` return
//! `true` and `a_key_a_package_sets_is_refused_even_at_an_equal_value`,
//! `a_rewritten_package_key_names_the_package_and_its_line` and
//! `a_package_key_is_never_nulled_out` fail; make it return `false` and
//! `a_decided_path_may_be_written` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, pact};

const TREE: &str = "serving-five-packages";
const COMPOSITE: &str = "deployments/composite/deployment.yaml";
const RULE: &str = "serving/a-package-field-written-outside-fill-in";
const NOTHING: &str = "serving/a-name-for-nothing";

fn shown(path: &str) -> serde_json::Value {
    let out = pact().args(["show", path]).output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_key_a_package_sets_is_refused_even_at_an_equal_value() {
    let copy = edited(
        TREE,
        COMPOSITE,
        "    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
        "    runs: [write-output]\n    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'pools.writers.runs'") && out.stdout.contains("'split@1'"), "{}", out.stdout);
    // The refusal points at the deployment's own line.
    assert!(out.stdout.contains("deployments/composite/deployment.yaml:"), "{}", out.stdout);
}

#[test]
fn a_rewritten_package_key_names_the_package_and_its_line() {
    // `pact show` refuses a document with an error, so that the package's
    // value is the one kept is held by `serving::resolve`'s own tests
    // (`the_deployment_writes_only_what_is_left_open`).
    let copy = edited(
        TREE,
        COMPOSITE,
        "    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
        "    can-run: [read-input, write-output]\n    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'split@1' sets 'pools.writers.can-run' here"), "{}", out.stdout);
    assert!(out.stdout.contains("The value of 'split@1' is kept."), "{}", out.stdout);
}

#[test]
fn a_package_key_is_never_nulled_out() {
    let copy = edited(TREE, COMPOSITE, "    forgets: {after: 60s}", "    forgets: {after: 60s}\n    kind: ~");
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'keeps.conversations.kind'"), "{}", out.stdout);
}

#[test]
fn a_fill_in_place_and_a_key_no_package_sets_may_be_written() {
    // The composite writes only those: it checks clean.
    assert_clean(&check_with(&["--deny-warnings"], serving_support::tree(TREE)));
}

#[test]
fn a_decided_path_may_be_written() {
    // `drafts` sets `pools.writers.settings.spec.drafts-per-round` to 4 and
    // lists it under `decided:`; the deployment may start it elsewhere.
    let copy = edited(
        TREE,
        COMPOSITE,
        "spec.method: ngram",
        "spec.method: ngram\n      spec.drafts-per-round: \"6\"",
    );
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn a_role_left_unbound_is_refused_and_merges_nothing() {
    let copy = edited(TREE, COMPOSITE, "roles: {experts: writers}", "roles: {}");
    let out = check(&copy);
    assert_refused(&out, NOTHING);
    assert!(out.stdout.contains("the role 'experts'"), "{}", out.stdout);
    // No pool called `experts` was laid down to draw refusals of its own.
    assert_eq!(out.count("schema/missing-field"), 0, "{}", out.stdout);
}

#[test]
fn a_binding_for_a_role_the_package_lacks_is_refused() {
    let copy = edited(
        TREE,
        COMPOSITE,
        "roles: {experts: writers}",
        "roles: {experts: writers, helpers: readers}",
    );
    let out = check(&copy);
    assert_refused(&out, NOTHING);
    assert!(out.stdout.contains("the role 'helpers'"), "{}", out.stdout);
}

#[test]
fn a_version_the_catalogue_lacks_is_refused() {
    let copy = edited(TREE, COMPOSITE, "{package: experts, version: 1", "{package: experts, version: 3");
    let out = check(&copy);
    assert_refused(&out, NOTHING);
    assert!(out.stdout.contains("version '3' of 'experts'"), "{}", out.stdout);
}

#[test]
fn a_package_the_catalogue_lacks_is_refused_once() {
    let copy = edited(TREE, COMPOSITE, "{package: experts, version: 1", "{package: expert, version: 1");
    let out = check(&copy);
    assert_refused(&out, "schema/no-such-name");
    assert_eq!(out.count(NOTHING), 0, "{}", out.stdout);
}

#[test]
fn a_role_bound_to_two_pools_writes_both_and_one_bound_to_a_work_names_it() {
    let tree = serving_support::tree(TREE);
    let all = shown(&tree.to_string_lossy());
    let pools = &all["deployments"]["composite"]["pools"];
    for pool in ["readers", "writers"] {
        assert_eq!(pools[pool]["settings"]["compile.graphs"], "full", "{pool}");
    }
    let alone = &all["packages"]["last-word"]["1"]["fixtures"]["alone"];
    assert_eq!(alone["route"]["answers-from"], "write-output");
}

// The keys of a keyed list's item (`does:` of a change, `scorer:` of a
// chooser, `from:`/`to:` of a route step) only say which of the package's
// items is meant: written again, they are the item's address, not a second
// write. A field of that item no package sets is the deployment's to write.
//
// Mutation, measured: in `Merge::deployment_into`, recurse with `item` rather
// than with the item stripped of its keys, and
// `a_deployment_adds_an_unset_field_to_a_package_s_keyed_item` fails with four
// refusals (on `.does`, `.scorer`, `.from` and `.to`).

const CHAT_B: &str = "deployments/chat-b-pd/deployment.yaml";

#[test]
fn a_deployment_adds_an_unset_field_to_a_package_s_keyed_item() {
    let copy = serving_support::edited_example(&[(
        CHAT_B,
        "  admits: {memory-under: 0.9}\n",
        "  admits: {memory-under: 0.9}\n  chooses-by: [{scorer: kv-transfer-cost, weight: 2}]\n  \
         then: [{from: read-prompt, to: write-answer, likely: 1}]\n\
         changes: [{does: replace-role, in-flight: drain, drain-within: 60s}]\n",
    )]);
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn a_deployment_rewriting_a_field_of_a_package_s_keyed_item_is_refused() {
    // kv-tiers@1 sets `weight: 4` on its `prefix-hit` scorer.
    let copy = serving_support::edited_example(&[(
        CHAT_B,
        "  admits: {memory-under: 0.9}\n",
        "  admits: {memory-under: 0.9}\n  chooses-by: [{scorer: prefix-hit, weight: 2}]\n",
    )]);
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'route.chooses-by.prefix-hit.weight'"), "{}", out.stdout);
    assert!(!out.stdout.contains("'route.chooses-by.prefix-hit.scorer'"), "{}", out.stdout);
}

/// One mistake, one message: a `uses:` line naming a version the catalogue
/// lacks merges nothing, and the fields that package would have written are
/// not refused as missing too.
///
/// Mutation, measured: make `serving::unresolved_uses_say_nothing_missing`
/// return at once and this test fails on "must have a 'work'".
#[test]
fn a_version_the_catalogue_lacks_is_the_one_thing_said() {
    let out = check(serving_support::edited_example(&[(
        "deployments/chat-a/deployment.yaml",
        "{package: aggregated, version: 1,",
        "{package: aggregated, version: 3,",
    )]));
    assert_refused(&out, NOTHING);
    assert_eq!(out.told.len(), 1, "one mistake, one message:\n{}", out.stdout);
}
