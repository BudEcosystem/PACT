//! **A record edit never changes a running revision** (docs/102 §8.6, §15
//! test 19): editing the engine record a locked deployment runs does not
//! compile the deployment against the head record. `pact compile` refuses
//! the lock as stale and prints nothing; put back, the record compiles the
//! revision to the very bytes it compiled to before; only `pact check
//! --lock` makes the edit part of a revision, and that revision is a new one
//! — a new lock digest, and the edit visible in what it compiles to.
//!
//! The same holds for every other kind of input the deployment reads: the
//! model row it loads, the package it pins, a scorer its package names, and
//! the cluster's probed facts.
//!
//! The hole: a revision named in a rollout, a rollback or a trace must be the
//! same thing every time it is compiled. A compile that silently read the
//! head record would hand a running revision an engine it was never checked
//! against.
//!
//! Mutations, measured:
//! - `lock::inputs` leaving out the engines
//!   (`crates/pact-loader/src/serving/lock.rs`) — the compile is made against
//!   the head record: `an_engine_edit_is_refused_and_never_compiled`,
//!   `put_back_it_compiles_to_the_same_bytes` and
//!   `only_a_new_lock_makes_the_edit_a_revision_and_it_is_a_new_one` fail
//!   (the compile succeeds and prints the new image);
//! - `lock::inputs` leaving out the scorers:
//!   `every_kind_of_input_is_held_the_same_way` fails on
//!   `records/scorers/kv-transfer-cost`.

mod serving_support;

use serving_support::*;

const D: &str = "chat-b-pd";
const STALE: &str = "serving/a-stale-lock";
const IMAGE: &str = "registry.example/token-engine-b:2.1";
const PATCHED: &str = "registry.example/token-engine-b:2.1-patched";

/// The worked catalogue, copied, with `chat-b-pd` locked, and what it
/// compiles to.
fn running() -> (String, Run) {
    let copy = edited_example(&[]);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert!(r.ok(), "{}{}", r.stdout, r.stderr);
    let c = compile(format!("{copy}/deployments/{D}"));
    assert!(c.ok(), "{}", c.stderr);
    assert_eq!(c.json()["revision"]["locked"], true);
    (copy, c)
}

fn edit(copy: &str, file: &str, from: &str, to: &str) {
    let p = format!("{copy}/{file}");
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(t.contains(from), "example drifted: {from:?} is not in {file}");
    std::fs::write(&p, t.replacen(from, to, 1)).unwrap();
}

#[test]
fn an_engine_edit_is_refused_and_never_compiled() {
    let (copy, before) = running();
    assert!(before.stdout.contains(IMAGE), "the image is what is compiled");
    edit(&copy, "engines/token-engine-b.yaml", IMAGE, PATCHED);
    let c = compile(format!("{copy}/deployments/{D}"));
    assert_eq!(c.code, 1, "compiled against the head record:\n{}", c.stdout);
    assert_eq!(c.stdout, "");
    assert!(!c.stderr.contains(PATCHED));
    assert_eq!(c.count(STALE), 1, "{}", c.stderr);
    assert!(c.stderr.contains("'engines/token-engine-b'"), "{}", c.stderr);
}

#[test]
fn put_back_it_compiles_to_the_same_bytes() {
    let (copy, before) = running();
    edit(&copy, "engines/token-engine-b.yaml", IMAGE, PATCHED);
    assert_eq!(compile(format!("{copy}/deployments/{D}")).code, 1);
    edit(&copy, "engines/token-engine-b.yaml", PATCHED, IMAGE);
    let again = compile(format!("{copy}/deployments/{D}"));
    assert!(again.ok(), "{}", again.stderr);
    assert_eq!(before.stdout, again.stdout, "the revision is not what it was");
}

#[test]
fn only_a_new_lock_makes_the_edit_a_revision_and_it_is_a_new_one() {
    let (copy, before) = running();
    edit(&copy, "engines/token-engine-b.yaml", IMAGE, PATCHED);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert!(r.ok(), "{}", r.stderr);
    let after = compile(format!("{copy}/deployments/{D}"));
    assert!(after.ok(), "{}", after.stderr);
    let (was, now) = (before.json(), after.json());
    assert_ne!(was["revision"]["lock"], now["revision"]["lock"], "the same revision for another engine");
    assert_eq!(was["revision"]["spec"], now["revision"]["spec"], "the deployment's own text did not change");
    assert_ne!(was["digest"], now["digest"]);
    assert!(after.stdout.contains(PATCHED) && !after.stdout.contains(&format!("\"{IMAGE}\"")));
}

#[test]
fn every_kind_of_input_is_held_the_same_way() {
    for (input, file, from, to) in [
        ("catalog.yaml#models/chat-model-b", "catalog.yaml", "fingerprint: \"chat-model-b weights r1, tokenizer r1\"", "fingerprint: \"chat-model-b weights r2, tokenizer r1\""),
        ("packages/pd-split/2", "packages/pd-split/2/package.yaml", "- {scorer: load}", "- {scorer: load, weight: 2}"),
        ("records/scorers/kv-transfer-cost", "records/scorers/kv-transfer-cost.yaml", "Picks the member the cache can be handed to most cheaply.", "Picks the cheapest member to hand the cache to."),
        ("clusters/site-a", "clusters/site-a/probed.yaml", "devices-seen: \"64\"", "devices-seen: \"63\""),
    ] {
        let (copy, _) = running();
        edit(&copy, file, from, to);
        let c = compile(format!("{copy}/deployments/{D}"));
        assert_eq!((c.code, c.stdout.as_str()), (1, ""), "{input}: compiled against the head record");
        assert!(c.count(STALE) >= 1 && c.stderr.contains(&format!("'{input}'")), "{input}:\n{}", c.stderr);
    }
}
