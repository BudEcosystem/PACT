//! **docs/102 §15 test 33: an air-gapped bundle is complete from the lock**
//! (§6.7 "Air-gapped", D17; §10 "air-gapped site, artefact missing" and
//! "engine fetches at start behind `egress: none`").
//!
//! The air-gapped edge fixture (`tests/trees/serving-airgap`, laid over the
//! worked catalogue) is locked in a copy, then bundled from the fixture's
//! folder of artefacts by digest (`.artefacts/sha256-<hex>`): the bundle
//! holds every artefact the lock needs and verifies on read; a file taken
//! out, or one byte changed, is refused by name; a source folder that lacks
//! one refuses the bundle with nothing written; and an engine that may fetch
//! at start is refused at check, before any bundle is made. Nothing is
//! fetched anywhere.
//!
//! Mutations, measured:
//! - letting an engine fetch at start offline (`fetches_at_start` in
//!   `crates/pact-loader/src/serving/profiles.rs` returning at once):
//!   `an_engine_that_may_fetch_at_start_is_refused_at_check`;
//! - an unsaid `fetches-at-start` read as `no`:
//!   `an_engine_that_may_fetch_at_start_is_refused_at_check`;
//! - `pact bundle` copying before verifying the source:
//!   `a_source_that_lacks_an_artefact_refuses_the_bundle_and_writes_nothing`;
//! - `--verify` skipping the hash: `a_complete_bundle_verifies_and_a_damaged_one_is_refused_by_name`;
//! - `--verify` trusting the manifest to say what the bundle holds (no
//!   completeness check, `--against` not rebuilding it from the lock):
//!   `a_manifest_edited_to_hide_a_missing_artefact_is_refused`;
//! - bundling past an error in a binding the bundle reads (bindings not
//!   inputs of an air-gapped lock):
//!   `an_error_in_a_binding_the_bundle_reads_refuses_it`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const MISSING: &str = "serving/a-bundle-missing-an-artefact";
const DOES_NOT_VERIFY: &str = "serving/an-artefact-that-does-not-verify";
const FETCHES: &str = "serving/fetches-at-start-unknown-offline";

/// The worked catalogue's `chat-model-a` row also names `edge-chat` under
/// `served-by`: the edge desk, bound to `chat-model-a`, is bound to
/// `edge-chat` by the gate, and so its suite and judge are in the bundle.
const SERVED_HERE: (&str, &str, &str) = (
    "catalog.yaml",
    "        deployment: chat-a\n",
    "        deployment: chat-a\n      - runtime: offline-engine\n        deployment: edge-chat\n",
);

/// The edge fixture over the worked catalogue, with `changes`.
fn edge(changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh("airgap");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-airgap"), &dst);
    for (file, from, to) in std::iter::once(&SERVED_HERE).chain(changes) {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The fixture's folder of artefacts, each in a file named after its digest.
fn source() -> PathBuf {
    tree("serving-airgap").join(".artefacts")
}

/// Lock the edge deployment of `dir` as `pact check --lock` does.
fn lock(dir: &Path) -> String {
    let d = dir.join("deployments/edge-chat");
    let r = run_in(None, &["check", "--lock", &s(&d)]);
    assert!(r.ok(), "{}\n{}", r.stdout, r.stderr);
    let text = std::fs::read_to_string(d.join("lock.yaml")).unwrap();
    text.lines().find_map(|l| l.strip_prefix("digest: ")).unwrap().trim_matches('"').to_string()
}

fn bundle(dir: &Path, from: &Path, to: &Path) -> Run {
    run_in(None, &["bundle", &s(&dir.join("deployments/edge-chat")), "--from", &s(from), "--to", &s(to)])
}

#[test]
fn a_complete_bundle_verifies_and_a_damaged_one_is_refused_by_name() {
    let dir = edge(&[]);
    let digest = lock(&dir);
    let out = fresh("airgap-bundle");
    let r = bundle(&dir, &source(), &out);
    assert!(r.ok(), "{}\n{}", r.stdout, r.stderr);
    let mut files: Vec<String> = std::fs::read_dir(out.join("artefacts")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    let mut want: Vec<String> = std::fs::read_dir(source()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    want.sort();
    assert_eq!(files, want, "every artefact the lock needs, and nothing else");

    let v = run_json(&["bundle", &s(&out), "--verify"]);
    assert_eq!(v["verified"], true, "{v:#}");
    assert_eq!(v["manifest"]["lock"], serde_json::json!(digest), "the manifest holds the lock digest");
    let kinds: Vec<&str> = v["manifest"]["artefacts"].as_array().unwrap().iter().map(|a| a["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["eval-set", "image", "judge-model", "signature-root", "tokenizer", "weights"]);

    // One file removed from the bundle: refused, naming kind, name and digest.
    let weights = v["manifest"]["artefacts"].as_array().unwrap().iter().find(|a| a["kind"] == "weights").unwrap().clone();
    let file = out.join(weights["from"].as_str().unwrap());
    let bytes = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let r = run_in(None, &["bundle", &s(&out), "--verify"]);
    assert_eq!((r.code, r.count(MISSING)), (1, 1), "{}", r.stderr);
    for part in ["the weights 'edge-weights'", weights["digest"].as_str().unwrap()] {
        assert!(r.stderr.contains(part), "{part} in {}", r.stderr);
    }

    // One byte changed: refused, saying what it hashes to.
    let mut changed = bytes.clone();
    changed[0] ^= 1;
    std::fs::write(&file, changed).unwrap();
    let r = run_in(None, &["bundle", &s(&out), "--verify"]);
    assert_eq!((r.code, r.count(DOES_NOT_VERIFY)), (1, 1), "{}", r.stderr);

    std::fs::write(&file, bytes).unwrap();
    assert!(run_in(None, &["bundle", &s(&out), "--verify"]).ok());
}

#[test]
fn a_source_that_lacks_an_artefact_refuses_the_bundle_and_writes_nothing() {
    let dir = edge(&[]);
    lock(&dir);
    let from = fresh("airgap-source");
    copy_tree(&source(), &from);
    let tokenizer = "sha256-fdd0de10ee27711c9b342d5cc33e391344d9363400ccb82eb5a3bc5445481e5c";
    std::fs::remove_file(from.join(tokenizer)).unwrap();
    let out = fresh("airgap-bundle");
    let r = bundle(&dir, &from, &out);
    assert_eq!((r.code, r.count(MISSING)), (1, 1), "{}", r.stderr);
    assert!(r.stderr.contains("the tokenizer 'edge-tokenizer'") && r.stderr.contains(tokenizer), "{}", r.stderr);
    assert!(!out.join("manifest.json").exists() && !out.join("artefacts").exists(), "nothing written");
}

#[test]
fn an_engine_that_may_fetch_at_start_is_refused_at_check() {
    for (from, to) in [("  fetches-at-start: no\n", "  fetches-at-start: unknown\n"), ("  fetches-at-start: no\n", "")] {
        let dir = edge(&[("engines/offline-engine.yaml", from, to)]);
        let out = check(&dir);
        assert_refused(&out, FETCHES);
        assert!(out.stdout.contains("engine 'offline-engine'") && out.stdout.contains("no way out"), "{}", out.stdout);
        // Refused before any bundle: the deployment does not compile.
        let r = run_in(None, &["check", "--lock", &s(&dir.join("deployments/edge-chat"))]);
        let b = bundle(&dir, &source(), &fresh("airgap-bundle"));
        assert!(!b.ok() && b.count(FETCHES) >= 1, "{}\n{}\n{}", r.stdout, b.stdout, b.stderr);
    }
}

/// A bundle that would hold no weights is refused as it is asked for, not
/// once it is written: `--verify` refuses such a one already.
///
/// Mutation, measured: not asking before the first file is written leaves a
/// folder no verify accepts.
#[test]
fn a_deployment_that_names_no_weights_is_refused_before_anything_is_written() {
    let dir = edge(&[("deployments/edge-chat/deployment.yaml", "      weights.artefact: edge-weights\n", "")]);
    lock(&dir);
    let out = fresh("airgap-bundle").join("to");
    let r = bundle(&dir, &source(), &out);
    assert_eq!((r.code, r.count("serving/a-bundle-with-no-weights")), (1, 1), "{}\n{}", r.stdout, r.stderr);
    assert!(!out.exists(), "nothing written");
}

#[test]
fn an_unlocked_deployment_is_refused_lock_it_first() {
    let dir = edge(&[]);
    let out = fresh("airgap-bundle");
    let r = bundle(&dir, &source(), &out);
    assert_eq!((r.code, r.count("serving/a-bundle-of-an-unlocked-revision")), (1, 1), "{}", r.stderr);
    assert!(r.stderr.contains("Lock it first"), "{}", r.stderr);
    assert!(!out.join("manifest.json").exists());
}

/// Mutation, measured: an artefact's `fetches-at-start` never read
/// (`may_fetch(…, false)` returning `None` for it) fails this test.
#[test]
fn an_artefact_that_fetches_at_start_is_refused_at_check() {
    let dir = edge(&[("records/artefacts/edge-weights.yaml", "fetches-at-start: no", "fetches-at-start: yes")]);
    let out = check(&dir);
    assert_refused(&out, FETCHES);
    assert!(out.stdout.contains("Artefact 'edge-weights', named by setting 'weights.artefact'"), "{}", out.stdout);
    // A file that says nothing of fetching is a file: not refused.
    let dir = edge(&[("records/artefacts/edge-weights.yaml", "fetches-at-start: no\n", "")]);
    assert_eq!(check(&dir).count(FETCHES), 0);
}

/// A manifest edited to leave out the tokenizer (and its file taken away)
/// no longer lists what is missing: `--verify --against` the deployment
/// builds the manifest from the lock again and refuses it. A manifest with
/// no weights, an empty one, or one whose lock is no digest, is refused by
/// `--verify` alone.
#[test]
fn a_manifest_edited_to_hide_a_missing_artefact_is_refused() {
    let dir = edge(&[]);
    lock(&dir);
    let out = fresh("airgap-bundle");
    assert!(bundle(&dir, &source(), &out).ok());
    let manifest = out.join("manifest.json");
    let mut m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    let artefacts = m["artefacts"].as_array_mut().unwrap();
    let tokenizer = artefacts.iter().position(|a| a["kind"] == "tokenizer").unwrap();
    let gone = artefacts.remove(tokenizer);
    std::fs::remove_file(out.join(gone["from"].as_str().unwrap())).unwrap();
    std::fs::write(&manifest, serde_json::to_string_pretty(&m).unwrap()).unwrap();
    assert!(run_in(None, &["bundle", &s(&out), "--verify"]).ok(), "the manifest alone cannot tell");
    let r = run_in(None, &["bundle", &s(&out), "--verify", "--against", &s(&dir.join("deployments/edge-chat"))]);
    assert_eq!(r.code, 1, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stderr.contains("serving/a-bundle-that-is-not-the-locks") && r.stderr.contains("the tokenizer 'edge-tokenizer'"), "{}", r.stderr);
    let artefacts = m["artefacts"].as_array_mut().unwrap();
    artefacts.retain(|a| a["kind"] != "weights");
    std::fs::write(&manifest, serde_json::to_string_pretty(&m).unwrap()).unwrap();
    let r = run_in(None, &["bundle", &s(&out), "--verify"]);
    assert_eq!(r.code, 1, "no weights: {}", r.stderr);
    assert!(r.stderr.contains("serving/a-bundle-manifest-that-cannot-be-whole"), "{}", r.stderr);

    std::fs::write(&manifest, r#"{"deployment": "", "lock": "", "artefacts": []}"#).unwrap();
    let r = run_in(None, &["bundle", &s(&out), "--verify"]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert!(r.stderr.contains("serving/a-bundle-manifest-that-cannot-be-whole"), "{}", r.stderr);
}

/// A binding the bundle reads names a judge that is no model: the lock of an
/// air-gapped revision holds its bindings, so the error is one of the
/// deployment's inputs and the bundle is refused, never made without the
/// judge.
#[test]
fn an_error_in_a_binding_the_bundle_reads_refuses_it() {
    let dir = edge(&[]);
    lock(&dir);
    let binding = dir.join("bindings/edge-desk.yaml");
    let text = std::fs::read_to_string(&binding).unwrap();
    std::fs::write(&binding, text.replace("judges: [rank-model-a]", "judges: [no-such-judge]")).unwrap();
    let out = fresh("airgap-bundle");
    let r = bundle(&dir, &source(), &out);
    assert_eq!(r.code, 1, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stderr.contains("bindings/edge-desk.yaml"), "{}", r.stderr);
    assert!(!out.join("manifest.json").exists(), "nothing written");
}
