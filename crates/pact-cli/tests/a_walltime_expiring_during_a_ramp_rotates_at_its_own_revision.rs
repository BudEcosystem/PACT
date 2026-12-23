//! **A walltime expiring during a ramp rotates at its own revision**
//! (docs/102 §6.7 "rotate before walltime", §8.7 rule 10, §10 "Slurm
//! walltime"; plan §5 edge case).
//!
//! The batch fixture (`tests/trees/serving-batch`, two one-machine jobs on
//! site B's scheduler) is ramping from one revision to the next: half the
//! traffic on each. The old revision's jobs reach their walltime first. Their
//! replacement is the **old** revision — its label, its stored engine key —
//! never the head being ramped to; the ramp's share is kept, not moved; and
//! with no devices free for the overlap the reservation waits, its expiry
//! the `on-stall` trigger.
//!
//! Mutations, measured (each made in
//! `crates/pact-control/src/substrate/rotation.rs`, seen to fail this test,
//! and undone):
//! - the replacement at head (`rd`'s revision) instead of the job's;
//! - the fingerprint read from head's pool instead of the stored revision's;
//! - the shift op moving the split (`steps` set to the ramp's next share) or
//!   not naming the kept share;
//! - capacity ignored (`stalls` never true).

use std::path::Path;

use camino::{Utf8Path, Utf8PathBuf};
use pact_control::change::OpKind;
use pact_control::observed::{Capacity, Observed, StoredRevision};
use pact_control::substrate::rotation::{Job, rotate_jobs, stalls};
use pact_loader::serving::lock::{Lock, compute};
use pact_loader::serving::resolved::{ObservedSlice, ResolvedDeployment};
use pact_loader::serving::{Checked, resolve};
use pact_render::TargetRecord;

fn repo() -> std::path::PathBuf {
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

/// The batch fixture over the worked catalogue, its pool's batch written as
/// `batch` (the one thing the two revisions differ in).
fn batch(batch: &str) -> Checked {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pact-ramp-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    copy(&repo().join("examples/serving"), &dir);
    copy(&repo().join("tests/trees/serving-batch"), &dir);
    let file = dir.join("deployments/batch-chat/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("batch.max-running: \"64\"", &format!("batch.max-running: \"{batch}\""))).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap(), &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let root: Utf8PathBuf = Utf8Path::from_path(&dir).unwrap().to_path_buf();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn compiled(c: &Checked) -> (ResolvedDeployment, Lock) {
    let m = resolve::merged(&c.catalogue()).into_iter().find(|m| !m.is_fixture && m.name == "batch-chat").unwrap();
    let lock = compute(&c.catalogue(), &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&c.catalogue(), &m, None).unwrap();
    (rd, lock)
}

fn stored(rd: &ResolvedDeployment, lock: &Lock) -> StoredRevision {
    StoredRevision {
        spec: rd.revision.spec.clone(),
        lock: Some(lock.digest.clone()),
        short: lock.short(),
        compiled: rd.to_json(),
        file: None,
    }
}

const UNIT: &str = "batch-chat#pool/together/unit";

#[test]
fn a_walltime_expiring_during_a_ramp_rotates_at_its_own_revision() {
    let old_c = batch("64");
    let (old, old_lock) = compiled(&old_c);
    let new_c = batch("128");
    let (head, head_lock) = compiled(&new_c);
    assert_ne!(old_lock.short(), head_lock.short(), "two revisions");
    // The old revision's engine key, stored when it was compiled; head's
    // differs only where a test makes it differ, so make it differ.
    let mut old_stored = stored(&old, &old_lock);
    old_stored.compiled["pools"][0]["engine"]["key"]["build"] = serde_json::json!("1.4-old");
    let slurm = TargetRecord::from_catalogue(&new_c.catalogue(), "render-targets", "slurm").unwrap();

    let observed = Observed {
        deployment: "batch-chat".into(),
        taken_at: 600_000,
        generation_seen: Some(4),
        slice: ObservedSlice {
            split_shares: vec![(old_lock.short(), 0.5), (head_lock.short(), 0.5)],
            ..ObservedSlice::default()
        },
        running: vec![old_stored, stored(&head, &head_lock)],
        capacity: [("gpu-48g".to_string(), Capacity { free: 2, total: 12 })].into_iter().collect(),
        ..Observed::default()
    };
    let job = |lock: &Lock, started_at: u64| Job {
        unit: UNIT.into(),
        pool: Some("together".into()),
        revision: lock.short(),
        started_at,
        rotations: 0,
        replicas: 2,
    };
    // The old jobs started first; the ramp's new ones a day later.
    let rotations = rotate_jobs(&head, &slurm, &observed, &[job(&head_lock, 86_400), job(&old_lock, 0)]);
    assert_eq!(rotations.len(), 2);
    let first = &rotations[0];
    assert_eq!(first.revision, old_lock.short(), "the old revision's jobs fall due first, and are replaced at the old revision");
    assert_eq!(first.replace_at, 7 * 86_400 - 3_600);
    assert!(first.ops.iter().all(|o| o.revision == old_lock.short()), "never at head: {:#?}", first.ops);
    let verify = first.ops.iter().find(|o| o.op == OpKind::Verify).unwrap();
    assert!(verify.checks.iter().any(|c| c.contains("\"build\":\"1.4-old\"")), "the old revision's stored fingerprint: {:#?}", verify.checks);
    let shift = first.ops.iter().find(|o| o.op == OpKind::ShiftSplit).unwrap();
    assert!(shift.steps.is_empty(), "the ramp's shares are not moved by a rotation");
    assert!(shift.checks.iter().any(|c| *c == format!("split '{}' kept at 0.5", old_lock.short())), "{:#?}", shift.checks);
    assert!(!stalls(first), "two devices free for two one-device jobs");

    // The ramp's own jobs rotate at head, a day later; by then the overlap's
    // devices are the old rotation's, so this one waits — on-stall.
    let second = &rotations[1];
    assert_eq!(second.revision, head_lock.short());
    assert!(second.ops.iter().all(|o| o.revision == head_lock.short()));
    assert!(stalls(second), "{:#?}", second.ops[0]);

    // Whichever revision is head, the old jobs rotate the same way.
    let again = rotate_jobs(&old, &slurm, &observed, &[job(&old_lock, 0)]);
    assert_eq!(again[0].ops, first.ops);
}
