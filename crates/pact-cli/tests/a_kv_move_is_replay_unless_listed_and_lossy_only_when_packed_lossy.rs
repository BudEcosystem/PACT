//! **A KV move is replay unless listed, and lossy only when packed lossy**
//! (docs/102 §8.1 class S, §8.4: "migrate (replay unless `kv-move` is
//! listed)", §10 "KV fingerprint mismatch across revisions").
//!
//! A revision names the kept state it carries over (`revision.migrate:
//! [conversations]`). The diff moves it — `kv.export` from the running end,
//! `kv.import` into the target's — only when the running end's engine lists
//! `kv.export`, the target end's lists `kv.import`, and the state
//! fingerprints of the two ends are known and equal. Otherwise the target
//! recomputes it (replay): exact, whatever the codec. A move through a codec
//! the engine marks lossy (`packed-as: fp8`, `precisions.fp8.lossy: yes`)
//! is lossy, and owes the gate; through an exact codec (`bf16`) it is not.
//! At run time, a move between two different fingerprints is refused
//! (`serving/kv-across-fingerprints`).
//!
//! Mutations, measured (in `crates/pact-control/src/change/`): `diff.rs`
//! `migrations` moving without asking the engines (`listed` made `true`)
//! fails `without_the_verbs_kept_state_is_replayed`; not comparing the
//! fingerprints fails `a_moved_layout_is_replayed_and_never_moved_across`;
//! marking every packed move lossy fails `an_exact_codec_moves_exactly`;
//! never marking one fails `a_lossy_codec_makes_the_move_lossy`; and
//! `fence.rs` dropping the fingerprint check fails the run-time assertion.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::diff::{EngineFacts, diff, diff_with};
use pact_control::change::fence::{KV_ACROSS, Write, admit};
use pact_control::change::{Class, Migration, MoveHow};
use pact_control::observed::Observed;
use support::*;

const FILE: &str = "deployments/observed/deployment.yaml";
const ENGINE: &str = "engines/token-engine-b.yaml";
const VERBS: &str = "verbs:\n  kv.export:\n    source: \"the engine's manual, sending a request's cache to another instance (illustrative)\"\n    \
call: {shape: http, method: POST, path: /kv/export}\n    needs-first: [equal-fingerprint]\n    if-pre-empted: abort-safe\n    \
on-lease-expiry: resume\n    reversible: yes\n  kv.import:\n    source: \"the engine's manual, taking a request's cache from another instance (illustrative)\"\n    \
call: {shape: http, method: POST, path: /kv/import}\n    needs-first: [equal-fingerprint]\n    if-pre-empted: abort-safe\n    \
on-lease-expiry: resume\n    reversible: yes\n";

/// Revision N and N+1 (the writers' floor raised, and `target` edits), on a
/// catalogue whose token engine lists the KV verbs when `verbs`; with
/// `both` edits made in both.
fn migrate(verbs: bool, both: &[(&str, &str)], target: &[(&str, &str)]) -> Vec<Migration> {
    let mut common: Vec<(&str, &str, &str)> = both.iter().map(|(f, t)| (FILE, *f, *t)).collect();
    if verbs {
        common.push((ENGINE, "verbs:\n", VERBS));
    }
    let n = checked(&overlay("serving-observed", &common));
    let (rd, lock) = compile(&n, "observed");
    let mut next = common.clone();
    next.push((FILE, "writers: {at-least: 2,", "writers: {at-least: 3,"));
    next.extend(target.iter().map(|(f, t)| (FILE, *f, *t)));
    let t = checked(&overlay("serving-observed", &next));
    let (trd, tlock) = compile(&t, "observed");
    let o: Observed = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    let d = diff_with(&trd, &tlock, &o, &EngineFacts::from_catalogue(&t.catalogue()));
    assert!(d.refusals.is_empty(), "{:#?}", d.refusals);
    assert!(d.classes.contains(&Class::S), "{:?}", d.classes);
    assert_eq!(diff(&trd, &tlock, &o).migrations.iter().map(|m| m.how).collect::<Vec<_>>(), [MoveHow::Replay], "with no catalogue, nothing is moved");
    d.migrations
}

const HOME: &str = "    home: readers\n";

#[test]
fn without_the_verbs_kept_state_is_replayed() {
    let m = migrate(false, &[], &[]);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].keep.as_str(), m[0].how, m[0].lossy), ("conversations", MoveHow::Replay, false));
    assert!(m[0].why.contains("kv.export"), "{}", m[0].why);
}

#[test]
fn listed_verbs_and_the_same_state_move_it() {
    let m = migrate(true, &[], &[]);
    assert_eq!((m[0].how, m[0].lossy), (MoveHow::Move, false), "{:?}", m);
}

#[test]
fn a_lossy_codec_makes_the_move_lossy() {
    let m = migrate(true, &[(HOME, "    home: readers\n    packed-as: fp8\n")], &[]);
    assert_eq!((m[0].how, m[0].lossy), (MoveHow::Move, true), "{:?}", m);
    assert!(m[0].why.contains("fp8"), "{}", m[0].why);
}

#[test]
fn an_exact_codec_moves_exactly() {
    let m = migrate(true, &[(HOME, "    home: readers\n    packed-as: bf16\n")], &[]);
    assert_eq!((m[0].how, m[0].lossy), (MoveHow::Move, false), "{:?}", m);
}

#[test]
fn a_moved_layout_is_replayed_and_never_moved_across() {
    let m = migrate(
        true,
        &[(HOME, "    home: readers\n    packed-as: fp8\n")],
        &[
            ("settings: {cache.block-size: \"16\"", "settings: {cache.block-size: \"32\""),
            ("settings: {cache.block-size: \"16\"", "settings: {cache.block-size: \"32\""),
        ],
    );
    assert_eq!((m[0].how, m[0].lossy), (MoveHow::Replay, false), "a replay is exact: {:?}", m);
    assert!(m[0].why.contains("fingerprints"), "{}", m[0].why);

    // At run time, a move between two states is refused outright.
    let across = Write {
        path: "keeps.conversations".into(),
        writer: "engine-agent".into(),
        verb: Some("kv.import".into()),
        state: Some(("sha256:a".into(), "sha256:b".into())),
        ..Write::default()
    };
    assert_eq!(admit(&across, &Observed::default()).unwrap_err().rule, KV_ACROSS);
}
