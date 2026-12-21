//! Shared by `pact-control`'s tests: load a catalogue the way `pact` does,
//! lay a test tree over a copy of the worked catalogue, compile one
//! deployment, store it as a running revision, build an observed state in
//! which every pool runs at its floor, and render a set of targets.
//!
//! The specification is `spec/schema.yaml` read from the repository, and the
//! built-in model catalogue `models/catalog.yaml`, so these tests load exactly
//! what the binary would.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use pact_control::observed::{Capacity, Observed, StoredRevision};
use pact_loader::serving::lock::{Lock, compute};
use pact_loader::serving::resolved::{ObservedSlice, ObservedUnit, ResolvedDeployment};
use pact_loader::serving::{Checked, Merged, resolve};
use pact_render::{Piece, RenderSet, Request, TargetRecord};

/// The repository's root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn utf8(p: PathBuf) -> Utf8PathBuf {
    Utf8PathBuf::from_path_buf(p).expect("a UTF-8 path")
}

/// The specification, read and found sound.
pub fn schema() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    s
}

/// The model catalogue `pact` ships.
pub fn builtin_models() -> String {
    std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap()
}

/// The catalogue at `root`, loaded and checked.
pub fn checked(root: &Utf8Path) -> Checked {
    pact_loader::serving::checked(root, &schema(), &builtin_models())
}

/// `examples/serving`, loaded and checked; it must be clean.
pub fn example() -> Checked {
    let c = checked(&utf8(repo().join("examples/serving")));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// Copy a tree, files in name order.
pub fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    let mut entries: Vec<_> = std::fs::read_dir(src).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

/// An empty folder of its own under the target directory.
pub fn fresh(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = repo()
        .join("target")
        .join("control-tests")
        .join(format!("{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A copy of `examples/serving` with `tests/trees/<tree>` laid over it (when
/// `tree` is not empty), then each `(file, from, to)` edit applied: the text
/// `from` in the catalogue-relative `file` replaced, once, by `to` (an empty
/// `from` writes `to` as the whole file). Returns the copy's folder.
pub fn overlay(tree: &str, changes: &[(&str, &str, &str)]) -> Utf8PathBuf {
    let dir = fresh(if tree.is_empty() { "example" } else { tree });
    copy_tree(&repo().join("examples/serving"), &dir);
    if !tree.is_empty() {
        copy_tree(&repo().join("tests/trees").join(tree), &dir);
    }
    for (file, from, to) in changes {
        let path = dir.join(file);
        if from.is_empty() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, to).unwrap();
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
    }
    utf8(dir)
}

/// The merged deployment `name` of `c`.
pub fn merged(c: &Checked, name: &str) -> Merged {
    resolve::merged(&c.catalogue())
        .into_iter()
        .find(|m| !m.is_fixture && m.name == name)
        .unwrap_or_else(|| panic!("no deployment {name}"))
}

/// One deployment, resolved, with the lock it would be given now (as
/// `pact-render`'s test support does).
pub fn compile(c: &Checked, name: &str) -> (ResolvedDeployment, Lock) {
    let m = merged(c, name);
    let cat = c.catalogue();
    let lock = compute(&cat, &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap_or_else(|d| panic!("{d:?}"));
    (rd, lock)
}

/// `rd` under `lock` as a running revision stores it: what `pact compile`
/// printed.
pub fn stored(rd: &ResolvedDeployment, lock: &Lock) -> StoredRevision {
    StoredRevision {
        spec: rd.revision.spec.clone(),
        lock: Some(lock.digest.clone()),
        short: lock.short(),
        compiled: rd.to_json(),
        file: None,
    }
}

/// An observed state in which every pool of `rd` runs its `at-least` units
/// (one when it says none), all ready, at `lock`'s revision and generation 1,
/// with `free` as `(device class, free, total)`; the control plane reads what
/// the lock needs, time is in sync, and nothing else is going on.
pub fn running(rd: &ResolvedDeployment, lock: &Lock, free: &[(&str, u64, u64)]) -> Observed {
    let units: Vec<ObservedUnit> = rd
        .pools
        .iter()
        .map(|p| {
            let n = p.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1);
            ObservedUnit {
                unit: p.unit.id.clone(),
                revision: Some(lock.short()),
                pool: Some(p.name.clone()),
                generation: Some(1),
                replicas: Some(n),
                ready: Some(n),
                restarts: Some(0),
                ..ObservedUnit::default()
            }
        })
        .collect();
    let mut units = units;
    units.sort_by(|a, b| a.unit.cmp(&b.unit));
    Observed {
        deployment: rd.deployment.clone(),
        taken_at: 0,
        generation_seen: Some(1),
        fence: None,
        control_plane: lock.needs.clone(),
        time_sync: Some(true),
        slice: ObservedSlice {
            units,
            ..ObservedSlice::default()
        },
        running: vec![stored(rd, lock)],
        capacity: free
            .iter()
            .map(|(class, f, t)| ((*class).to_string(), Capacity { free: *f, total: *t }))
            .collect::<BTreeMap<_, _>>(),
        ..Observed::default()
    }
}

/// `rd` under `lock` rendered on `targets` (render-target records of `c`),
/// each on its record's substrate, with the pieces `rd`'s site profile runs.
pub fn render(rd: &ResolvedDeployment, lock: &Lock, c: &Checked, targets: &[&str]) -> RenderSet {
    let cat = c.catalogue();
    let requests: Vec<Request> = targets
        .iter()
        .map(|t| {
            let record = TargetRecord::from_catalogue(&cat, "render-targets", t).unwrap_or_else(|| panic!("no render target {t}"));
            let renderer = pact_render::renderer(record.renderer.as_deref().unwrap_or_default())
                .unwrap_or_else(|| panic!("no renderer for {t}"));
            let substrate = record.substrate.as_deref().and_then(|s| TargetRecord::from_catalogue(&cat, "substrates", s));
            Request {
                target: (*t).to_string(),
                renderer,
                record,
                substrate,
                mode: None,
            }
        })
        .collect();
    let profile: Vec<Piece> = rd
        .cluster
        .profile
        .as_ref()
        .map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect())
        .unwrap_or_default();
    pact_render::render(rd, lock, &requests, &profile)
}
