//! An engine with a growing cache draws a memory line, and one with none does
//! not (docs/101 test 36, the admission half; research rule 9 as §4.12i reads
//! it: `serving/admission-with-no-memory-line`).
//!
//! The hole: `route.admits.memory-under` is optional, so a deployment whose
//! engine keeps a cache that grows with the requests in flight could admit
//! requests until memory ran out. The opposite mistake matters as much: an
//! engine that keeps nothing growing (`vector-engine`, which turns texts into
//! vectors) must not be asked for a line. Whether a cache grows is read from
//! the engine record's `keeps.<kind>.grows`, never from its name. Measured
//! before the rule, on `tests/trees/serving-families`' `chat-a` with its
//! `admits:` taken out: `OK — loaded cleanly`.
//!
//! Mutation, measured: in `load::admission`, return before looking at the
//! engines and `a_growing_cache_with_no_line_is_refused` fails; require the
//! line of every deployment and `the_fixture_checks_clean` fails on `vector-a`;
//! drop the range check and `a_line_that_is_not_a_share_of_memory_is_refused`
//! fails.

mod serving_support;
use serving_support::*;

const TREE: &str = "serving-families";
const CHAT: &str = "deployments/chat-a/deployment.yaml";
const RULE: &str = "serving/admission-with-no-memory-line";
const LINE: &str = "  admits: {memory-under: 0.9}\n";

/// `vector-a` draws no memory line, and its engine keeps nothing that grows.
#[test]
fn the_fixture_checks_clean() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `chat-a`'s `admits:` taken out.
#[test]
fn a_growing_cache_with_no_line_is_refused() {
    let out = check(edited(TREE, CHAT, LINE, ""));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'token-engine' keeps 'kv'"), "{}", out.stdout);
}

/// Mutation: `vector-engine` lists a kept store of vectors with `grows: yes`
/// — then `vector-a` needs a line too.
#[test]
fn an_engine_that_starts_keeping_a_growing_cache_needs_a_line() {
    let grows = "keeps:\n  vectors:\n    source: the engine's manual, recent vectors\n    grows: yes\nprecisions:";
    let out = check(edited(TREE, "engines/vector-engine.yaml", "precisions:", grows));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'vector-engine' keeps 'vectors'"), "{}", out.stdout);
}

/// Mutation: the same store with `grows: no`.
#[test]
fn a_cache_that_does_not_grow_needs_no_line() {
    let still = "keeps:\n  vectors:\n    source: the engine's manual, recent vectors\n    grows: no\nprecisions:";
    assert_clean(&check(edited(TREE, "engines/vector-engine.yaml", "precisions:", still)));
}

/// Mutation: `memory-under: 0.9` → `1.2`, `0`, `-0.1`; and → `1`, which is all
/// of memory and reads.
#[test]
fn a_line_that_is_not_a_share_of_memory_is_refused() {
    for bad in ["1.2", "0", "-0.1"] {
        let out = check(edited(TREE, CHAT, "memory-under: 0.9", &format!("memory-under: {bad}")));
        assert_refused(&out, RULE);
        assert_eq!(out.count(RULE), 1, "{bad}: {}", out.stdout);
    }
    assert_clean(&check(edited(TREE, CHAT, "memory-under: 0.9", "memory-under: 1")));
}

/// Mutation: `admits:` taken out and the engine's record made a `baseline` —
/// reported as a note under the same rule, not enforced.
#[test]
fn a_baseline_record_reports_the_missing_line() {
    let out = check(edited_all(
        TREE,
        &[
            (CHAT, LINE, ""),
            ("engines/token-engine.yaml", "record-basis: exact", "record-basis: baseline"),
        ],
    ));
    assert_eq!(out.severity_of(RULE), Some("note"), "{}", out.stdout);
}

/// Docs/101 test 36, the budget half: the item engine keeps nothing that
/// grows, so the budget printed for a pool on it sums its weights and its
/// own terms and no cache term. The model is made too large for its quarter
/// of a device so the refusal prints every term.
///
/// Mutation, measured: give `engines/item-engine.yaml` a `kv` memory term
/// and this test fails on the printed budget.
#[test]
fn an_item_engine_s_printed_budget_has_no_cache_term() {
    let out = check(edited_example(&[(
        "catalog.yaml",
        "    size:\n      value: 500M\n",
        "    size:\n      value: 100B\n",
    )]));
    assert_refused(&out, "loader/a-unit-that-cannot-hold-its-model");
    let line = out
        .stdout
        .lines()
        .find(|l| l.contains("weights of 'vector-model-a'"))
        .unwrap_or_else(|| panic!("no budget printed:\n{}", out.stdout));
    assert!(line.contains("'activations'") && line.contains("'overhead'"), "{line}");
    assert!(!line.contains("kv") && !line.contains("cache"), "{line}");
}
