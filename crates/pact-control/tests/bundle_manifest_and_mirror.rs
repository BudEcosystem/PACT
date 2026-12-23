//! **The air-gap bundle's manifest, verification and mirror** (docs/102 §6.7
//! "Air-gapped", D17; §10 "air-gapped site, artefact missing" and "mirror
//! would collect a rollback artefact"; §15 test 33).
//!
//! On the air-gapped edge fixture (`tests/trees/serving-airgap`, laid over
//! the worked catalogue and locked in each test's copy), the manifest of the
//! locked revision names every artefact by kind, name and digest; one with no
//! digest is refused by name; a revision that is not locked is refused; every
//! file is verified on read; and the mirror keeps what a revision that may
//! still run names.
//!
//! Mutations, measured (each made in `crates/pact-control/src/bundle/`, seen
//! to fail the test named, and undone):
//! - the signature roots left out of the manifest:
//!   `a_locked_revision_names_every_artefact_by_kind_name_and_digest`;
//! - the eval sets and judges left out:
//!   `a_locked_revision_names_every_artefact_by_kind_name_and_digest`;
//! - the `locked` check removed from `manifest::build`:
//!   `an_unlocked_revision_is_refused_lock_it_first`;
//! - an artefact record with no digest skipped instead of refused:
//!   `an_artefact_with_no_digest_is_refused_by_kind_and_name`;
//! - `verify` skipping the hash, or reading a missing file as empty bytes:
//!   `every_artefact_is_verified_on_read_by_its_digest`;
//! - a retired revision kept forever (`keeps-previous-for` ignored):
//!   `the_mirror_keeps_what_a_revision_that_may_still_run_names`.

mod support;

use pact_control::bundle::check::{check as verify, sha256};
use pact_control::bundle::manifest::{DOES_NOT_VERIFY, MISSING, NO_DIGEST, UNLOCKED, build as manifest};
use pact_control::bundle::mirror::{COLLECTS_A_LIVE_ARTEFACT, Held, live};
use pact_control::bundle::{Manifest, collect, retains};
use pact_loader::serving::Checked;
use pact_loader::serving::lock::{Lock, print, read};
use pact_loader::serving::resolved::ResolvedDeployment;
use support::*;

/// The worked catalogue's `chat-model-a` row also names `edge-chat` under
/// `served-by`: the edge desk, bound to `chat-model-a`, is then bound to
/// `edge-chat` — by the gate, and so in its bundle.
pub const SERVED_HERE: (&str, &str, &str) = (
    "catalog.yaml",
    "        deployment: chat-a\n",
    "        deployment: chat-a\n      - runtime: offline-engine\n        deployment: edge-chat\n",
);

/// The edge fixture laid over the worked catalogue, with `changes`, locked
/// (as `pact check --lock` would), and compiled from its lock.
fn locked(changes: &[(&str, &str, &str)]) -> (Checked, ResolvedDeployment, Lock) {
    let mut all = vec![SERVED_HERE];
    all.extend_from_slice(changes);
    let dir = overlay("serving-airgap", &all);
    let c = checked(&dir);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (_, lock) = compile(&c, "edge-chat");
    std::fs::write(dir.join("deployments/edge-chat/lock.yaml"), print(&lock)).unwrap();
    let c = checked(&dir);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let m = merged(&c, "edge-chat");
    let written = read(&m.node).expect("the lock just written");
    let rd = pact_loader::serving::resolved::resolve(&c.catalogue(), &m, Some(&written)).unwrap();
    assert!(rd.revision.locked);
    (c, rd, written)
}

/// The fixture's artefact files, by the name a bundle gives them.
fn fixture_file(from: &str) -> Option<Vec<u8>> {
    let file = from.strip_prefix("artefacts/")?;
    std::fs::read(repo().join("tests/trees/serving-airgap/.artefacts").join(file)).ok()
}

#[test]
fn a_locked_revision_names_every_artefact_by_kind_name_and_digest() {
    let (c, rd, lock) = locked(&[]);
    let m = manifest(&c.catalogue(), &rd, &lock).unwrap_or_else(|r| panic!("{r:#?}"));
    assert_eq!(m.lock, lock.digest);
    let got: Vec<(&str, &str)> = m.artefacts.iter().map(|a| (a.kind.as_str(), a.name.as_str())).collect();
    assert_eq!(
        got,
        [
            ("eval-set", "edge-desk"),
            ("image", "offline-engine"),
            ("judge-model", "rank-model-a"),
            ("signature-root", "site-root"),
            ("tokenizer", "edge-tokenizer"),
            ("weights", "edge-weights"),
        ],
        "sorted by kind and name"
    );
    for a in &m.artefacts {
        assert_eq!(a.from, format!("artefacts/sha256-{}", a.digest.strip_prefix("sha256:").unwrap()));
    }
    // The same lock, the same manifest, byte for byte.
    let (c2, rd2, lock2) = locked(&[]);
    let again = manifest(&c2.catalogue(), &rd2, &lock2).unwrap();
    assert_eq!(serde_json::to_string(&m.to_json()).unwrap(), serde_json::to_string(&again.to_json()).unwrap());
}

#[test]
fn an_unlocked_revision_is_refused_lock_it_first() {
    let c = checked(&overlay("serving-airgap", &[]));
    let (rd, lock) = compile(&c, "edge-chat");
    assert!(!rd.revision.locked);
    let refused = manifest(&c.catalogue(), &rd, &lock).unwrap_err();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].rule, UNLOCKED);
    assert!(refused[0].action.contains("Lock it first"), "{}", refused[0].action);
}

#[test]
fn an_artefact_with_no_digest_is_refused_by_kind_and_name() {
    let (c, rd, lock) = locked(&[
        ("records/artefacts/edge-weights.yaml", "digest: \"sha256:70375ca6b337855a3da05744834fbfb50c5313570849282848153aca96b38de9\"\n", ""),
        ("engines/offline-engine.yaml", "  digest: \"sha256:93f6c78956e4f2be22c8bd3ba411420334e2f57f303bcf38b8f458de806becd5\"\n", ""),
    ]);
    let refused = manifest(&c.catalogue(), &rd, &lock).unwrap_err();
    let said: Vec<(&str, String)> = refused.iter().map(|r| (r.rule, r.fact.clone())).collect();
    assert_eq!(said.len(), 2, "{said:#?}");
    assert!(refused.iter().all(|r| r.rule == NO_DIGEST), "{said:#?}");
    assert!(said.iter().any(|(_, f)| f.contains("the image 'offline-engine'")), "{said:#?}");
    assert!(said.iter().any(|(_, f)| f.contains("the weights 'edge-weights'")), "{said:#?}");
}

fn fixture_digest(from: &str) -> std::io::Result<Option<String>> {
    Ok(fixture_file(from).map(|b| sha256(&b)))
}

#[test]
fn every_artefact_is_verified_on_read_by_its_digest() {
    let (c, rd, lock) = locked(&[]);
    let m = manifest(&c.catalogue(), &rd, &lock).unwrap();
    assert!(verify(&m, &fixture_digest).is_empty(), "{:#?}", verify(&m, &fixture_digest));

    // One file gone: refused naming its kind, name and digest.
    let weights = m.artefacts.iter().find(|a| a.kind == "weights").unwrap().clone();
    let gone = verify(&m, &|f| if f == weights.from { Ok(None) } else { fixture_digest(f) });
    assert_eq!(gone.len(), 1, "{gone:#?}");
    assert_eq!(gone[0].rule, MISSING);
    for part in ["weights", "'edge-weights'", weights.digest.as_str()] {
        assert!(gone[0].fact.contains(part), "{part} in {}", gone[0].fact);
    }

    // One byte changed: refused, the digest it hashes to said.
    let changed = verify(&m, &|f| {
        Ok(fixture_file(f).map(|mut b| {
            if f == weights.from {
                b[0] ^= 1;
            }
            sha256(&b)
        }))
    });
    assert_eq!(changed.len(), 1, "{changed:#?}");
    assert_eq!(changed[0].rule, DOES_NOT_VERIFY);
    assert!(changed[0].fact.contains("hash to sha256:"), "{}", changed[0].fact);
}

fn one(lock: &str, digests: &[&str]) -> Manifest {
    Manifest {
        deployment: "edge-chat".into(),
        lock: lock.into(),
        artefacts: digests
            .iter()
            .enumerate()
            .map(|(i, d)| pact_control::bundle::Artefact {
                kind: "weights".into(),
                name: format!("w{i}"),
                digest: (*d).to_string(),
                from: String::new(),
            })
            .collect(),
    }
}

#[test]
fn the_mirror_keeps_what_a_revision_that_may_still_run_names() {
    let (a, b, c) = (sha256(b"a"), sha256(b"b"), sha256(b"c"));
    let running = one("sha256:new", &[&a]);
    let previous = one("sha256:old", &[&b]);
    let long_gone = one("sha256:older", &[&c]);
    let held = [
        Held { manifest: &running, retired_at: None },
        Held { manifest: &previous, retired_at: Some(1_000) },
        Held { manifest: &long_gone, retired_at: Some(10) },
    ];
    let keeps = Some(std::time::Duration::from_secs(3_600));
    let may_run = live(&held, keeps, 4_000);
    assert_eq!(may_run.iter().map(|m| m.lock.as_str()).collect::<Vec<_>>(), ["sha256:new", "sha256:old"]);
    assert!(retains(&may_run, &a) && retains(&may_run, &b) && !retains(&may_run, &c));

    // The rollback artefact of the previous revision: refused, naming it.
    let r = collect(&may_run, &b).unwrap_err();
    assert_eq!(r.rule, COLLECTS_A_LIVE_ARTEFACT);
    assert!(r.fact.contains("sha256:old") && r.fact.contains("'w0'"), "{}", r.fact);
    assert!(collect(&may_run, &c).is_ok());

    // Past keeps-previous-for, or with no previous revision kept, it may go.
    assert!(!retains(&live(&held, keeps, 4_601), &b));
    assert!(!retains(&live(&held, None, 1_001), &b));
}

/// A help desk bound to `chat-model-b`, whose deployment `chat-b-pd` may fall
/// back to `chat-model-a`, which `edge-chat` serves.
const HELP_DESK: (&str, &str, &str) = (
    "bindings/help-desk.yaml",
    "",
    "workspace: help-desk\nbinds:\n  - {agent: help-desk, model: chat-model-b}\nsuite: {digest: \"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\", cases: 4}\njudges: [rank-model-a]\n",
);
const FALLS_BACK: (&str, &str, &str) = (
    "deployments/chat-b-pd/deployment.yaml",
    "route:\n",
    "callers:\n  standard:\n    falls-back-to: [chat-model-a]\n    falls-back-when: {statistic: share, over: 1m, more-than: \"0.05\"}\nroute:\n",
);

/// The bundle holds the eval set of every workspace the gate holds the
/// change for: the help desk is bound to `edge-chat` through `chat-b-pd`'s
/// fallback, and its suite is in the bundle beside the edge desk's.
///
/// Mutation, measured: building the eval sets from the models the pools
/// load (not `gate::bound::bound`) fails this test.
#[test]
fn a_workspace_bound_through_a_fallback_has_its_eval_set_in_the_bundle() {
    let (c, rd, lock) = locked(&[HELP_DESK, FALLS_BACK]);
    let bound: Vec<String> = pact_control::gate::bound::bound(&c.catalogue(), "edge-chat").iter().map(|b| b.workspace().to_string()).collect();
    assert_eq!(bound, ["edge-desk", "help-desk"]);
    let m = manifest(&c.catalogue(), &rd, &lock).unwrap_or_else(|r| panic!("{r:#?}"));
    let sets: Vec<&str> = m.artefacts.iter().filter(|a| a.kind == "eval-set").map(|a| a.name.as_str()).collect();
    assert_eq!(sets, ["edge-desk", "help-desk"]);
}

/// What the bundle of an air-gapped revision holds beyond its engines and
/// weights — the bound workspaces' bindings, their judges, the signature
/// roots — is pinned by its lock: one lock digest, one bundle.
///
/// Mutation, measured: leaving the `egress: none` inputs out of
/// `lock::inputs` fails this test.
#[test]
fn an_air_gapped_lock_pins_the_bindings_judges_and_roots_its_bundle_reads() {
    let (_, _, lock) = locked(&[]);
    for key in ["bindings/edge-desk", "records/artefacts/rank-model-a", "records/artefacts/site-root"] {
        assert!(lock.inputs.contains_key(key), "{key}: {:?}", lock.inputs.keys().collect::<Vec<_>>());
    }
    let (_, _, other) = locked(&[(
        "bindings/edge-desk.yaml",
        "sha256:72cc4d0287fa097ec93350a6a2d9715e3ec261140c38788f4ef93f7c616f3bee",
        "sha256:72cc4d0287fa097ec93350a6a2d9715e3ec261140c38788f4ef93f7c616f3bef",
    )]);
    assert_ne!(lock.digest, other.digest, "another eval set is another lock");
}
