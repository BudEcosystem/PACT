//! Engine state never crosses fingerprints (docs/102 §6.8 walker invariants,
//! §10 "KV fingerprint mismatch across revisions", §15 test 21).
//!
//! A hop that hands an engine's own working state between two pools pairs
//! one member of each. Under `pairs-within: revision` (or nothing written)
//! the two are members of one revision, which was checked as a whole. Under
//! `pairs-within: fingerprint` they may be of two revisions, and are paired
//! only when the state one hands on has the fingerprint the other reads
//! (docs/102 §4.4: model, engine build, connector, layout and the payload's
//! attributes). Two ports whose fingerprints are known and differ can never
//! be paired, and one whose fingerprint has an unknown part shows nothing:
//! `pact walk` refuses both, under `serving/kv-across-fingerprints`.
//!
//! The fixture is `tests/trees/serving-walker`'s `paired`, laid over a copy
//! of `examples/serving`: both pools split the model two ways, so the
//! fingerprints agree.
//!
//! Mutation, measured: pairing across pools without comparing the
//! fingerprints (`across_fingerprints` returning `None`) fails
//! `two_layouts_are_two_states_and_are_never_paired` and
//! `an_unknown_part_shows_nothing_and_is_refused`; comparing them under
//! `revision` too fails `within_one_revision_the_pair_is_the_revisions`.

mod serving_support;

use std::path::PathBuf;

use serving_support::*;

const RULE: &str = "serving/kv-across-fingerprints";

fn laid(changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh("serving-walker");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-walker"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst
}

const DEPLOYMENT: &str = "deployments/paired/deployment.yaml";
/// The writers' unit, the second written in the file.
const WRITERS: &str = "    runs: [write-answer]\n    models: [chat-model-b]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}";
const WRITERS_ONE_WAY: &str = "    runs: [write-answer]\n    models: [chat-model-b]\n    unit: {devices-per-pod: 1, parallel: {tp: 1}}";

fn walk(root: &PathBuf) -> Run {
    let checked = check_with(&["--deny-warnings"], root);
    assert_clean(&checked);
    run_in(None, &["walk", &root.join("deployments/paired").to_string_lossy()])
}

#[test]
fn one_state_on_both_ends_is_paired() {
    let r = walk(&laid(&[]));
    assert!(r.ok(), "{}", r.stderr);
    assert_eq!(r.count(RULE), 0);
    assert!(r.stdout.contains("pairs within fingerprint"), "{}", r.stdout);
}

#[test]
fn two_layouts_are_two_states_and_are_never_paired() {
    let r = walk(&laid(&[(DEPLOYMENT, WRITERS, WRITERS_ONE_WAY)]));
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
    assert!(r.stderr.contains("fingerprints differ"), "{}", r.stderr);
}

#[test]
fn within_one_revision_the_pair_is_the_revisions() {
    let r = walk(&laid(&[(DEPLOYMENT, WRITERS, WRITERS_ONE_WAY), (DEPLOYMENT, "  pairs-within: fingerprint\n", "")]));
    assert!(r.ok(), "{}", r.stderr);
    assert_eq!(r.count(RULE), 0);
    assert!(r.stdout.contains("pairs within revision"), "{}", r.stdout);
}

#[test]
fn an_unknown_part_shows_nothing_and_is_refused() {
    let r = walk(&laid(&[("engines/walk-engine.yaml", "attributes: [number-format]", "attributes: [number-format, block-size]")]));
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
    assert!(r.stderr.contains("unknown: block-size"), "{}", r.stderr);
}
