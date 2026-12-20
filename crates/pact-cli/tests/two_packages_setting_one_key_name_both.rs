//! **Two packages that set one key name both** (docs/102 §5.2 step 3,
//! acceptance test 5).
//!
//! One field has one writer (docs/101 rule 5, applied to packages). When two
//! packages a deployment uses give one key two values, the merge keeps the
//! first and refuses with `serving/two-packages-set-one-field`, pointing at
//! the later package's line and noting the earlier one's, and naming both as
//! `name@version`. Two packages giving one key the SAME value agree: that is
//! not a conflict (docs/102 §17.2).
//!
//! The hole, measured before: the first merge let the later package
//! win in silence — `tiers` setting `when-the-picker-is-down: queue` over
//! `split`'s `refuse` loaded clean, and the deployment served with a picker
//! fallback `split` exists to forbid.
//!
//! Mutation, measured: replace the `two-packages-set-one-field` push in
//! `Merge::package_into` (`serving/resolve.rs`) with `*into = from.clone()`
//! (let the later package win silently) and
//! `two_values_for_one_key_are_refused_naming_both_packages_and_both_lines`
//! and `a_keyed_list_merges_by_its_keys_and_a_clash_inside_an_item_is_named`
//! fail — each copy loads clean.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited};

const TREE: &str = "serving-five-packages";
const TIERS: &str = "packages/tiers/1/package.yaml";
const RULE: &str = "serving/two-packages-set-one-field";

#[test]
fn two_values_for_one_key_are_refused_naming_both_packages_and_both_lines() {
    let copy = edited(
        TREE,
        TIERS,
        "  route:\n    chooses-by:",
        "  route:\n    when-the-picker-is-down: queue\n    chooses-by:",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    // Once for the composite; `tiers` alone in its fixture has no `split`.
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'split@1'") && out.stdout.contains("'tiers@1'"), "{}", out.stdout);
    assert!(out.stdout.contains("'route.when-the-picker-is-down'"), "{}", out.stdout);
    assert!(out.stdout.contains("'refuse'") && out.stdout.contains("'queue'"), "{}", out.stdout);
    assert!(out.stdout.contains("the value of 'split@1' is kept"), "{}", out.stdout);
    // Both lines: the later package's, and a note at the earlier one's.
    assert!(out.stdout.contains("packages/tiers/1/package.yaml:"), "{}", out.stdout);
    assert!(out.stdout.contains("packages/split/1/package.yaml:"), "{}", out.stdout);
}

#[test]
fn two_packages_giving_one_key_one_value_agree() {
    let copy = edited(
        TREE,
        TIERS,
        "  route:\n    chooses-by:",
        "  route:\n    when-the-picker-is-down: refuse\n    chooses-by:",
    );
    // The package changed, so the deployment's pin moves with it.
    let copy = serving_support::repinned(&copy);
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn a_keyed_list_merges_by_its_keys_and_a_clash_inside_an_item_is_named() {
    // `chooses-by` is keyed by `scorer`: `tiers` adding `load` with another
    // weight is the same item, and the weight is the clash.
    let copy = edited(
        TREE,
        TIERS,
        "      - {scorer: session-affinity, keeps: conversations, weight: 4}",
        "      - {scorer: session-affinity, keeps: conversations, weight: 4}\n      - {scorer: load, weight: 2}",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'route.chooses-by.load.weight'"), "{}", out.stdout);
}

#[test]
fn two_packages_starting_the_route_at_two_works_are_both_named() {
    let copy = edited(
        TREE,
        TIERS,
        "  route:\n    chooses-by:",
        "  route:\n    starts-at: write-output\n    chooses-by:",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'split@1' and 'tiers@1' both set 'route.starts-at'"), "{}", out.stdout);
}
