//! **A rewrite record is checked** (docs/102 §7.5; plan §4.3, §5).
//!
//! A rewrite is data: a match, names bound into it, one-atom conditions and a
//! spec patch. `pact check` holds each record to what the matcher can use:
//! an operation that exists, a match narrower than it, conditions that each
//! compare one value with a literal or a named fact (a measured value over a
//! stated window, a percentile at a stated quantile), a patch of literals and
//! bound names onto fields its target has, and fixtures and records that
//! exist. The worked rewrites and the fixture tree check clean.
//!
//! Each case below is one change to one clean record, written into a copy of
//! `examples/serving`, refused under one rule.

mod serving_support;

use std::path::Path;

use serving_support::{assert_clean, assert_refused, check_with, copy_tree, example, fresh, tree};

/// A clean rewrite every case changes one line of.
const BASE: &str = "\
description: A case.
matches: {node: flow.ask, kind: decode, pool-has: {model.routed-experts: present}}
binds: {pool: matched.pool, width: fact.unit.devices-per-pod}
applies-when:
  - {fact: model.routed-experts, more-than: \"8\"}
  - {metric: batch-size, statistic: percentile, at: p50, over: 1h, more-than: \"128\"}
produces:
  into: deployment
  patch:
    pools: {\"bind:pool\": {settings: {compile.graphs: piecewise}}}
";

/// A copy of the worked catalogue holding `text` as `rewrites/case.yaml`.
fn with_case(text: &str) -> String {
    let dst = fresh("rewrite-case");
    copy_tree(&example(), &dst);
    let dir = dst.join("rewrites");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("case.yaml"), text).unwrap();
    dst.to_string_lossy().into_owned()
}

/// `BASE` with `from` replaced by `to` (which must be in it).
fn case(from: &str, to: &str) -> String {
    assert!(BASE.contains(from), "the case drifted: {from:?} is not in BASE");
    BASE.replacen(from, to, 1)
}

/// The worked catalogue, the fixture tree laid over it, and the base case
/// check clean with `--deny-warnings`.
///
/// Mutation, measured: refusing every `fact:` comparison value fails the
/// worked catalogue (decode-to-wide-ep compares with
/// `fact:unit.devices-per-pod`).
#[test]
fn the_worked_rewrites_and_the_fixture_tree_check_clean() {
    assert_clean(&check_with(&["--deny-warnings"], example()));
    let dst = fresh("rewrite-tree");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-rewrites"), &dst);
    assert_clean(&check_with(&["--deny-warnings"], &dst));
    assert_clean(&check_with(&["--deny-warnings"], with_case(BASE)));
}

fn refused(text: String, rule: &str) {
    let out = check_with(&[], Path::new(&text));
    assert_refused(&out, rule);
}

/// An operation, a plugin name, a fact, a record or a fixture that names
/// nothing is refused where it is written.
///
/// Mutation, measured: accepting any `plugin:` op unread fails the second
/// case; reading a fact path's head as any word fails the third.
#[test]
fn a_name_for_nothing_is_refused() {
    let rule = "serving/a-name-for-nothing";
    refused(with_case(&case("node: flow.ask", "node: flow.asks")), rule);
    refused(with_case(&case("node: flow.ask", "node: plugin:no-such-plugin/attend")), rule);
    refused(with_case(&case("pool-has: {model.routed-experts", "pool-has: {routed-experts-of-the-model")), rule);
    refused(with_case(&case("width: fact.unit.devices-per-pod", "width: record.scorers/no-such-scorer.build")), rule);
    refused(with_case(&format!("{BASE}decomposes: flow.nothing\n")), rule);
    refused(with_case(&format!("{BASE}fixtures:\n  - {{before: no-such-deployment, after: chat-a}}\n")), rule);
    refused(
        with_case(&case("  into: deployment\n", "  into: record\n  record: scorers/no-such-scorer\n").replace("pools: {\"bind:pool\": {settings: {compile.graphs: piecewise}}}", "build: {version: \"2\"}")),
        rule,
    );
}

/// A condition that is not one comparison of one value is refused.
///
/// Mutation, measured: dropping the `over` check fails the first case;
/// dropping the `at` check fails the second; letting `present: no` on a
/// measured value through fails the third; dropping the operator check fails
/// the fourth.
#[test]
fn a_condition_that_is_not_one_atom_is_refused() {
    let rule = "serving/a-rewrite-condition-that-is-not-one-atom";
    refused(with_case(&case(", over: 1h", "")), rule);
    refused(with_case(&case("at: p50, ", "")), rule);
    refused(with_case(&case("more-than: \"128\"}", "present: no}")), rule);
    refused(with_case(&case("more-than: \"8\"}", "more-than: \"4*2\"}")), rule);
    refused(with_case(&case("more-than: \"8\"}", "more-than: \"8\", over: 1h}")), rule);
    refused(with_case(&case("more-than: \"128\"}", "more-than: lots}")), rule);
    refused(with_case(&case("{fact: model.routed-experts, more-than: \"8\"}", "{more-than: \"8\"}")), rule);
    let none = BASE.replacen(
        "applies-when:\n  - {fact: model.routed-experts, more-than: \"8\"}\n  - {metric: batch-size, statistic: percentile, at: p50, over: 1h, more-than: \"128\"}\n",
        "applies-when: []\n",
        1,
    );
    assert_ne!(none, BASE);
    refused(with_case(&none), rule);
}

/// A patch that writes outside what its target may be written is refused:
/// a field no deployment has; a binding line beyond `served-as`; a field of a
/// workspace only a host's catalogue may hold.
///
/// Mutation, measured: not walking a deployment patch against the schema
/// fails the first case; ignoring a binding patch's keys other than `binds`
/// fails the second; not reading `host-only` fails the third.
#[test]
fn a_patch_outside_its_target_is_refused() {
    let rule = "serving/a-rewrite-patch-outside-its-target";
    refused(with_case(&case("{settings:", "{setings:")), rule);
    let binding = case("  into: deployment\n", "  into: binding\n").replace(
        "pools: {\"bind:pool\": {settings: {compile.graphs: piecewise}}}",
        "workspace: elsewhere\n    binds: [{agent: desk, model: chat-model-b, served-as: {loop: l, workspace-digest: d, deployment: chat-a}}]",
    );
    refused(with_case(&binding), rule);
    let workspace = case("  into: deployment\n", "  into: workspace\n")
        .replace("pools: {\"bind:pool\": {settings: {compile.graphs: piecewise}}}", "models: {deployments: {chat-a: {cluster: site-a}}}");
    refused(with_case(&workspace), rule);
}
