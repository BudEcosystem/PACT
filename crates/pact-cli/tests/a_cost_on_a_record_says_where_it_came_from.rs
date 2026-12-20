//! Docs/102 §4.5, §6.2: a token's `costs:` — what using a capability costs —
//! carry each figure with where it came from. A figure with no `provenance:`
//! is `serving/a-cost-without-provenance`, refused where it is written; a
//! figure written `value: unknown` claims nothing and needs none. (The same
//! rule refuses any cost written inside a package; that half is the packages rule's.)
//!
//! The hole: `figure.provenance` is optional everywhere else, so before these checks a
//! record's cost loaded with no source and would have been priced as fact.
//! Measured: the first mutation printed `OK`.
//!
//! Mutation, measured: making `check_costs` return at once fails both refusal
//! tests; dropping its `value: unknown` exemption fails
//! `an_unknown_cost_needs_no_source`.

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";
const ENGINE: &str = "engines/token-engine.yaml";
const COST: &str = "serving/a-cost-without-provenance";
const PROVENANCE: &str =
    "        provenance: {source: \"the engine's manual, pipeline schedules\"}\n";

#[test]
fn a_cost_with_its_source_loads() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: the `pp` token's `idle-share` cost loses its `provenance:`.
#[test]
fn a_cost_with_no_provenance_is_refused_at_the_cost() {
    let out = check(edited(TREE, ENGINE, PROVENANCE, ""));
    assert_refused(&out, COST);
    assert_eq!(out.count(COST), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'idle-share'") && out.stdout.contains("token-engine.yaml:"));
}

/// Mutations: the cost is `value: unknown` and has no `provenance:`.
#[test]
fn an_unknown_cost_needs_no_source() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (ENGINE, PROVENANCE, ""),
            (ENGINE, "value: 10%", "value: unknown"),
        ],
    )));
}

/// Mutation: the plugin's `lookahead.depth` token gains a cost with no
/// provenance — a plugin record is held the same way.
#[test]
fn a_plugins_cost_is_held_the_same_way() {
    let out = check(edited(
        TREE,
        "records/engine-plugins/lookahead.yaml",
        "      source: the plugin's readme, settings\n",
        "      source: the plugin's readme, settings\n      costs:\n        memory: {value: 2 GiB}\n",
    ));
    assert_refused(&out, COST);
    assert!(out.stdout.contains("lookahead.yaml:"), "{}", out.stdout);
}
