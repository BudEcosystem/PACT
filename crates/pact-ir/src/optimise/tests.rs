//! The optimiser end to end on `tests/trees/serving-optimiser` laid over a
//! copy of `examples/serving`, with the patch laid over the catalogue by a
//! test-local RFC 7386 merge onto the deployment or record it targets (what
//! S3's `rewrite::apply` does), so propose, evaluate and accept are measured
//! here before every slice has landed. The tests under `crates/*/tests`
//! reach the same paths through the public API.

use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use pact_doc::Node;
use pact_loader::serving::{Checked, ladder::merge_patch};
use serde_json::{Value, json};

use super::compiled::{self, Apply};
use super::*;
use crate::build::{Inputs, build};
use crate::ir::{AN_ACCEPT_WITHOUT_A_BASE, Ir, Level, Obligation};
use crate::rewrite::{Candidate, Into as PatchInto, Patch};

pub(super) const DEPLOYMENT: &str = "tuned-chat";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    let mut entries: Vec<_> = std::fs::read_dir(src).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

/// A fresh copy of the worked catalogue with the optimiser's tree over it.
pub(super) fn fixture(label: &str) -> Utf8PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = repo().join("target/ir-tests").join(format!("optimise-{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    copy(&repo().join("examples/serving"), &dir);
    copy(&repo().join("tests/trees/serving-optimiser"), &dir);
    Utf8PathBuf::from_path_buf(dir).unwrap()
}

pub(super) fn load(root: &Utf8Path) -> Checked {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

pub(super) fn ir_of(c: &Checked) -> Ir {
    let (rd, lock) = compiled::compile(c, DEPLOYMENT, true).expect("compiles");
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    build(&inputs)
}

/// What S3's apply does to a deployment or a record, here.
// The signature of `rewrite::apply`, which `Apply` names.
#[allow(clippy::result_large_err)]
pub(super) fn apply_here(catalogue: &Node, patch: &Patch) -> Result<Node, Refusal> {
    let refused = || Refusal::new(crate::rewrite::A_PATCH_WHOSE_TARGET_IS_NOT_THERE, "no such target", "a target", "none", "name one");
    let body = pact_doc::parse_yaml(&patch.body.to_string(), Utf8Path::new("patch.json")).map_err(|_| refused())?;
    let path: Vec<String> = match patch.into {
        PatchInto::Deployment => vec!["deployments".into(), patch.target.clone()],
        PatchInto::Record => {
            let (s, n) = patch.target.split_once('/').ok_or_else(refused)?;
            vec!["records".into(), s.into(), n.into()]
        }
        _ => return Err(refused()),
    };
    let mut out = catalogue.clone();
    let mut at = &mut out;
    for k in &path {
        at = &mut at.as_map_mut().ok_or_else(refused)?.get_mut(k).ok_or_else(refused)?.node;
    }
    *at = merge_patch(at, &body);
    Ok(out)
}

pub(super) fn candidate(rewrite: &str, level: Level, into: PatchInto, target: &str, body: Value) -> Candidate {
    Candidate {
        id: format!("{rewrite}@{target}#work/write-answer"),
        rewrite: rewrite.into(),
        node: format!("{target}#work/write-answer"),
        level,
        bindings: BTreeMap::new(),
        conditions: vec![("metric queue-depth mean over 1h more-than 8".into(), crate::rewrite::Verdict::Holds)],
        patch: Patch::new(into, target, body),
        obligation: Obligation::Exact,
    }
}

fn ceiling() -> Candidate {
    candidate("raise-the-ceiling", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-most": 6}}}}))
}

fn floor() -> Candidate {
    candidate("keep-a-floor", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-least": 2}}}}))
}

fn propose_here(ir: &Ir, c: &Checked, cands: &[Candidate]) -> Vec<Proposal> {
    super::propose::propose_with(ir, &c.catalogue(), cands, &Objective::default(), &Ledger::default(), 0, &apply_here)
}

fn accept_here(p: &Proposal, base: Option<&Revision>, head: &Key, c: &Checked) -> Outcome {
    let a: Apply = &apply_here;
    super::accept::accept_with(p, base, head, &Evidence { catalogue: &c.authored, cat: c.catalogue() }, &Ledger::default(), 0, a)
}

/// The catalogue at `root` with the accepted document written back as the
/// deployment's file, loaded again: the head after the accept.
fn land_at(root: &Utf8Path, document: &str) -> Checked {
    std::fs::write(root.join("deployments").join(DEPLOYMENT).join("deployment.yaml"), document).unwrap();
    load(root)
}

/// docs/102 §15 test 37, here with the test's own apply. Mutation,
/// measured: letting `accept_with` go on with an empty base (skipping its
/// first check) fails this test.
#[test]
fn a_patch_lands_only_on_its_base() {
    let root = fixture("cas");
    let c = load(&root);
    let ir = ir_of(&c);
    let props = propose_here(&ir, &c, &[ceiling()]);
    assert_eq!(props.len(), 1);
    let p = &props[0];
    assert!(p.auto_accept && p.merged_by == MergedBy::Auto, "{:#}", p.to_json());
    assert_eq!(p.base, ir.key);

    let mut no_base = p.clone();
    no_base.base = Key::default();
    match accept_here(&no_base, None, &ir.key, &c) {
        Outcome::Refused(r) => assert_eq!(r.rule, AN_ACCEPT_WITHOUT_A_BASE),
        other => panic!("{:#}", other.to_json()),
    }
    let elsewhere = Key { spec: "sha256:elsewhere".into(), lock: ir.key.lock.clone(), inputs: None };
    assert_eq!(accept_here(p, None, &elsewhere, &c).word(), "propose-again", "a head that is not the base never lands");

    let Outcome::Accepted { base, document, spec } = accept_here(p, None, &ir.key, &c) else {
        panic!("{:#}", accept_here(p, None, &ir.key, &c).to_json())
    };
    assert_eq!(base, ir.key);
    let doc: Value = serde_json::from_str(&document).unwrap();
    assert_eq!(doc["replicas"]["pools"]["together"]["at-most"], json!(6));
    assert!(doc.get("lock").is_none());
    let head = land_at(&root, &document);
    assert_eq!(ir_of(&head).key.spec, spec, "the spec digest is the landed deployment's");
}

/// docs/102 §15 test 38, here. Mutation, measured: dropping the decided
/// check from `propose` (so a patch to `models` is auto-accepted) fails
/// this test; so does counting a predictor's move toward a free margin
/// whether or not it reads the path written (`reads_any` always true), or
/// checking a free value at `accept` with no margins (the review's probe:
/// admission at 1% of memory landed with no gate and no person).
#[test]
fn only_tuned_and_free_fields_are_auto_accepted() {
    let root = fixture("auto");
    let c = load(&root);
    let ir = ir_of(&c);
    let models = candidate("another-model", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"pools": {"together": {"models": ["chat-model-b"]}}}));
    let too_far = candidate("raise-the-ceiling", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-most": 64}}}}));
    let free = candidate("looser-admission", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"route": {"admits": {"memory-under": 0.95}}}));
    // A free value lands alone only when its promise is predicted to stay
    // within its margin by a predictor that READS what the patch writes:
    // `measured-elsewhere@1` copies another deployment's measurement onto
    // both sides and never reads `route.admits`, so its move of 0 is no
    // prediction of the admission line, and nothing lands on it — not from
    // `propose`, and not from a forged proposal at `accept`.
    let p = propose_here(&ir, &c, &[free]).remove(0);
    assert!(
        p.predicted.iter().any(|x| x.term == "latency:first-reply-within" && x.model == "measured-elsewhere@1" && x.high == Some(0.0)),
        "{:#}",
        p.to_json()
    );
    assert!(!p.auto_accept, "a move of 0 from a predictor that never reads the path holds no margin: {:#}", p.to_json());
    let mut forged = p.clone();
    forged.auto_accept = true;
    forged.merged_by = MergedBy::Auto;
    assert_eq!(accept_here(&forged, None, &ir.key, &c).word(), "needs-owner", "the margin is held again at the head");
    for cand in [models, too_far] {
        let props = propose_here(&ir, &c, &[cand]);
        let p = &props[0];
        assert!(!p.auto_accept, "{:#}", p.to_json());
        let paths = super::paths(&p.patch);
        assert_eq!(p.merged_by, MergedBy::FieldOwner { paths: paths.clone() });
        match accept_here(p, None, &ir.key, &c) {
            Outcome::NeedsOwner { merged_by, paths: on } => {
                assert_eq!(merged_by, MergedBy::FieldOwner { paths: paths.clone() });
                assert_eq!(on, paths);
            }
            other => panic!("{:#}", other.to_json()),
        }
        // A proposal that claims auto-accept is held to the head's decisions.
        let mut forged = p.clone();
        forged.auto_accept = true;
        if paths.iter().any(|x| x.ends_with("models") || x.ends_with("at-most")) {
            assert_eq!(accept_here(&forged, None, &ir.key, &c).word(), "needs-owner", "{paths:?}");
        }
    }
}

/// Mutation, measured: landing whatever the gate (`gated` always true), or
/// counting a verdict of any revision as covering it, each fails this test.
#[test]
fn a_gated_patch_lands_once_a_verdict_covers_it() {
    let root = fixture("gated");
    let c = load(&root);
    let ir = ir_of(&c);
    let batches = candidate("bigger-batches", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"pools": {"together": {"settings": {"batch.max-running": "192"}}}}));
    let props = propose_here(&ir, &c, &[batches]);
    let p = &props[0];
    assert!(p.auto_accept, "{:#}", p.to_json());
    let e = super::evaluate::evaluate_with(&ir, &c.catalogue(), &c.authored, p, &apply_here);
    assert!(e.refusals.is_empty(), "{:#}", e.to_json());
    assert_ne!(e.gate, "none", "{:#}", e.to_json());
    assert_eq!(accept_here(p, None, &ir.key, &c).word(), "needs-owner", "no verdict yet");

    // The patched revision, as a verdict is filed under it.
    let patched = apply_here(&c.authored, &p.patch).unwrap();
    let after = compiled::recheck(&patched, c.catalogue().schema);
    let (prd, plock) = compiled::compile(&after, DEPLOYMENT, false).unwrap();
    let revision = compiled::verdict_revision(&prd, &plock);
    let write = |rev: &str| {
        let bound = pact_loader::serving::bindings::bound_set_digest(&[("desk".into(), None)]);
        let suites: BTreeMap<String, String> = [("desk".to_string(), format!("sha256:{}", "a".repeat(64)))].into();
        let digest = pact_loader::serving::bindings::key_digest(rev, &bound, &suites, &BTreeMap::new());
        std::fs::create_dir_all(root.join("verdicts")).unwrap();
        std::fs::write(
            root.join("verdicts/batches.yaml"),
            format!(
                "key: {{revision: \"{rev}\", bound-set: \"{bound}\", suites: {{desk: \"{}\"}}, judges: {{}}, digest: \"{digest}\"}}\ngate: full\ndark: yes\nresults:\n  desk: {{passed: yes, cases-run: 6}}\n",
                suites["desk"]
            ),
        )
        .unwrap();
    };
    write(&format!("sha256:{}@sha256:{}", "b".repeat(64), "c".repeat(64)));
    let other = pact_loader::serving::checked(&root, c.catalogue().schema, "");
    assert_eq!(accept_here(p, None, &ir.key, &other).word(), "needs-owner", "a verdict of another revision covers nothing");
    write(&revision);
    let covered = pact_loader::serving::checked(&root, c.catalogue().schema, "");
    assert_eq!(ir_of(&covered).key, ir.key, "a verdict is no input of the revision");
    assert_eq!(accept_here(p, None, &ir.key, &covered).word(), "accepted");
}

/// Two proposals racing on one base: the first lands; the second, on
/// another tuned path, merges onto the new head; a third, on the path the
/// first wrote, is proposed again naming it. Mutation, measured: merging
/// without comparing the paths the head changed since the base fails this
/// test.
#[test]
fn two_racing_proposals_land_one_and_merge_or_repropose_the_other() {
    let root = fixture("race");
    let c = load(&root);
    let ir = ir_of(&c);
    let (rd, lock) = compiled::compile(&c, DEPLOYMENT, true).unwrap();
    let base = Revision::of(&rd, Some(&lock));
    let lower_ceiling = candidate("raise-the-ceiling", Level::L3, PatchInto::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-most": 5}}}}));
    let props = propose_here(&ir, &c, &[ceiling(), floor(), lower_ceiling]);
    assert_eq!(props.len(), 3);
    let find = |rw: &str, v: &Value| props.iter().find(|p| p.rewrite == rw && super::fields::paths(&p.patch.body).iter().any(|x| super::fields::written(&p.patch.body, x).as_ref() == Some(v))).unwrap().clone();
    let (first, second, third) = (find("raise-the-ceiling", &json!(6)), find("keep-a-floor", &json!(2)), find("raise-the-ceiling", &json!(5)));

    let Outcome::Accepted { document, .. } = accept_here(&first, None, &ir.key, &c) else { panic!() };
    let head_c = land_at(&root, &document);
    let head = ir_of(&head_c).key;
    assert_ne!(head, ir.key);

    assert_eq!(accept_here(&second, None, &head, &head_c).word(), "propose-again", "no base fields: nothing to merge against");
    match accept_here(&second, Some(&base), &head, &head_c) {
        Outcome::MergedOnto { head: onto, document, .. } => {
            assert_eq!(onto, head);
            let doc: Value = serde_json::from_str(&document).unwrap();
            assert_eq!(doc["replicas"]["pools"]["together"]["at-least"], json!(2));
            assert_eq!(doc["replicas"]["pools"]["together"]["at-most"], json!(6), "the head's change is kept");
        }
        other => panic!("{:#}", other.to_json()),
    }
    match accept_here(&third, Some(&base), &head, &head_c) {
        Outcome::ProposeAgain { why } => assert!(why.contains("replicas.pools.together.at-most"), "{why}"),
        other => panic!("{:#}", other.to_json()),
    }
}

/// Mutation, measured: proposing a patch the ledger holds back (dropping the
/// `held_until` check from `propose`) fails this test.
#[test]
fn the_ledger_holds_a_turned_down_patch_back() {
    let root = fixture("ledger");
    let c = load(&root);
    let ir = ir_of(&c);
    let p = propose_here(&ir, &c, &[ceiling()]).remove(0);
    let load = load_of(&c.catalogue(), &p.patch, DEPLOYMENT);
    assert_eq!(load, "unstated");
    let ledger = record(&Ledger::default(), &p, &load, "rejected", 100);
    let held = super::propose::propose_with(&ir, &c.catalogue(), &[ceiling()], &Objective::default(), &ledger, 200, &apply_here);
    assert!(held.is_empty(), "held back for an hour");
    let later = super::propose::propose_with(&ir, &c.catalogue(), &[ceiling()], &Objective::default(), &ledger, 100 + 3600, &apply_here);
    assert_eq!(later.len(), 1, "after the back-off it is proposed again");
    let ev = Evidence { catalogue: &c.authored, cat: c.catalogue() };
    assert_eq!(super::accept::accept_with(&p, None, &ir.key, &ev, &ledger, 200, &apply_here).word(), "propose-again");
}
