//! **A rewrite that matches everything is refused** (plan §5: "refused at
//! check: `matches` must narrow beyond the op").
//!
//! A match that names only an operation (`flow.ask`) would be proposed for
//! every node of it — every work of every deployment. `pact check` refuses it
//! (`serving/a-rewrite-that-matches-everything`) unless the match also names
//! a kind, an attribute or a fact of the pool. A level alone does not
//! narrow: every deployment's works are at L3. And a rewrite must hold at
//! least one condition (`serving/a-rewrite-condition-that-is-not-one-atom`).

mod serving_support;

use serving_support::{assert_clean, assert_refused, check_with, copy_tree, example, fresh};

const RULE: &str = "serving/a-rewrite-that-matches-everything";

fn with_match(matches: &str, applies_when: &str) -> String {
    let text = format!(
        "description: Capture graphs.\n\
         matches: {matches}\n\
         binds: {{pool: matched.pool}}\n\
         applies-when: {applies_when}\n\
         produces:\n  into: deployment\n  patch:\n    pools: {{\"bind:pool\": {{settings: {{compile.graphs: piecewise}}}}}}\n"
    );
    let dst = fresh("matches-everything");
    copy_tree(&example(), &dst);
    std::fs::create_dir_all(dst.join("rewrites")).unwrap();
    std::fs::write(dst.join("rewrites/everything.yaml"), text).unwrap();
    dst.to_string_lossy().into_owned()
}

const ONE: &str = "[{fact: settings.compile.graphs, present: no}]";

/// An operation alone, or with a level, is refused; a kind, an attribute or
/// a fact of the pool narrows it, and it checks clean.
///
/// Mutation, measured: counting `level:` as narrowing fails the second
/// assertion; counting an empty `attrs: {}` as narrowing fails the third;
/// refusing a match narrowed only by `attrs` fails the fifth.
#[test]
fn a_match_must_narrow_beyond_its_operation() {
    assert_refused(&check_with(&[], with_match("{node: flow.ask}", ONE)), RULE);
    assert_refused(&check_with(&[], with_match("{node: flow.ask, level: L3}", ONE)), RULE);
    assert_refused(&check_with(&[], with_match("{node: flow.ask, attrs: {}, pool-has: {}}", ONE)), RULE);
    assert_clean(&check_with(&["--deny-warnings"], with_match("{node: flow.ask, kind: decode}", ONE)));
    assert_clean(&check_with(&["--deny-warnings"], with_match("{node: flow.ask, attrs: {forks: \"yes\"}}", ONE)));
    assert_clean(&check_with(&["--deny-warnings"], with_match("{node: flow.ask, pool-has: {engine.settings.compile.graphs: present}}", ONE)));
}

/// A rewrite with no condition applies wherever it matches, whatever the
/// load: refused.
///
/// Mutation, measured: dropping the empty-list check fails this test (the
/// schema's `required:` is met by an empty list).
#[test]
fn a_rewrite_holds_at_least_one_condition() {
    assert_refused(&check_with(&[], with_match("{node: flow.ask, kind: decode}", "[]")), "serving/a-rewrite-condition-that-is-not-one-atom");
}
