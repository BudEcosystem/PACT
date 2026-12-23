//! Shared by the render tests: load a catalogue the way `pact` does, compile
//! one deployment, and render it with a given renderer and record.
//!
//! The specification is `spec/schema.yaml` read from the repository, and the
//! built-in model catalogue `models/catalog.yaml`, so these tests load exactly
//! what the binary would.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use pact_loader::serving::lock::{Lock, compute};
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Checked, Merged, resolve};
use pact_render::{Mode, Piece, RenderSet, Renderer, Request, TargetRecord};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn utf8(p: PathBuf) -> Utf8PathBuf {
    Utf8PathBuf::from_path_buf(p).expect("a UTF-8 path")
}

pub fn schema() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    s
}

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

pub fn merged(c: &Checked, deployment: &str) -> Merged {
    resolve::merged(&c.catalogue())
        .into_iter()
        .find(|m| !m.is_fixture && m.name == deployment)
        .unwrap_or_else(|| panic!("no deployment {deployment}"))
}

/// One deployment, resolved, with the lock it would be given now.
pub fn compile(c: &Checked, deployment: &str) -> (ResolvedDeployment, Lock) {
    let m = merged(c, deployment);
    let cat = c.catalogue();
    let lock = compute(&cat, &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap_or_else(|d| panic!("{d:?}"));
    (rd, lock)
}

/// A record read from its text, as `records/render-targets/<name>.yaml`.
pub fn record(name: &str, text: &str) -> TargetRecord {
    let node = pact_doc::parse_yaml(text, Utf8Path::new("r.yaml")).unwrap();
    TargetRecord::read("render-targets", name, &node)
}

/// `examples/serving/records/substrates/kubernetes.yaml`.
pub fn kubernetes() -> TargetRecord {
    let text = std::fs::read_to_string(repo().join("examples/serving/records/substrates/kubernetes.yaml")).unwrap();
    let node = pact_doc::parse_yaml(&text, Utf8Path::new("kubernetes.yaml")).unwrap();
    TargetRecord::read("substrates", "kubernetes", &node)
}

/// One request.
pub fn request<'a>(target: &str, renderer: &'a dyn Renderer, record: TargetRecord, mode: Option<Mode>) -> Request<'a> {
    Request { target: target.to_string(), renderer, record, substrate: Some(kubernetes()), mode }
}

/// Every piece a site can run.
pub fn every_piece() -> Vec<Piece> {
    Piece::ALL.to_vec()
}

pub fn render(rd: &ResolvedDeployment, lock: &Lock, set: &[Request], profile: &[Piece]) -> RenderSet {
    pact_render::render(rd, lock, set, profile)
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
    let dir = repo().join("target").join("render-tests").join(format!("{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `examples/serving` with `tests/trees/serving-every-line` laid over it: an
/// engine and a site that use every way a line reaches a process. Each record
/// spells the engine as it spells `token-engine-a`, and a process a record
/// puts beside an engine is given a program, variables and mounts, so that
/// every place a record lists is one some render writes.
pub fn every_line(label: &str) -> PathBuf {
    let dir = fresh(label);
    copy_tree(&repo().join("examples/serving"), &dir);
    copy_tree(&repo().join("tests/trees/serving-every-line"), &dir);
    let records = dir.join("records/render-targets");
    for e in std::fs::read_dir(records).unwrap().flatten() {
        let frontend = "cores: \"4\", memory: 8 GiB}";
        let limited = "cores: \"4\", memory: 8 GiB, cores-at-most: \"6\", memory-at-most: 12 GiB}";
        let mut text = String::new();
        for line in std::fs::read_to_string(e.path()).unwrap().replace(frontend, limited).lines() {
            text.push_str(line);
            text.push('\n');
            if line.trim_start().starts_with("token-engine-a: {") {
                text.push_str(&line.replace("token-engine-a", "whole-engine"));
                text.push('\n');
            }
            if line == "    restart-policy: Always" {
                text.push_str("    command: [runtime]\n    env: {AT: \"var:own-address\", TOKEN: \"secret:engine-token/value\", LEVEL: info}\n    mounts: yes\n    cores-at-most: 2\n    memory-at-most: 4 GiB\n");
            }
        }
        std::fs::write(e.path(), text).unwrap();
    }
    dir
}

pub fn as_utf8(p: &Path) -> Utf8PathBuf {
    utf8(p.to_path_buf())
}

pub mod probe;
