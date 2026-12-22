//! Shared by `pact-ir`'s tests (plan §3.9): load a catalogue the way `pact`
//! does, lay a test tree over a copy of the worked catalogue, compile one
//! deployment (its resolved form and lock), render it on named targets,
//! load a workspace and derive its demand from a trace, build the IR, and
//! print it.
//!
//! Each test file uses it with `mod support;`. The specification is
//! `spec/schema.yaml` read from the repository and the built-in model
//! catalogue `models/catalog.yaml`, so these tests load exactly what the
//! binary would. Tests that run the `pact` binary itself live in
//! `crates/pact-cli/tests/` (`serving_support::ir`, `::propose`, `::plan`):
//! only that crate's tests are given the binary's path.
//!
//! Owner: the foundation; shared after it (a change is a request).
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use pact_control::demand::Demand;
use pact_ir::build::{Inputs, WorkspaceInput};
use pact_ir::ir::Ir;
use pact_loader::serving::lock::{Lock, compute};
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Checked, Merged, resolve};
use pact_render::{Piece, RenderSet, Request, TargetRecord};

/// The repository's root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn utf8(p: PathBuf) -> Utf8PathBuf {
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
    let mut entries: Vec<_> = std::fs::read_dir(src).unwrap_or_else(|e| panic!("{}: {e}", src.display())).flatten().collect();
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
    let dir = repo().join("target").join("ir-tests").join(format!("{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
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

/// One deployment, resolved, with the lock it would be given now.
pub fn compile(c: &Checked, name: &str) -> (ResolvedDeployment, Lock) {
    let m = merged(c, name);
    let cat = c.catalogue();
    let lock = compute(&cat, &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap_or_else(|d| panic!("{d:?}"));
    (rd, lock)
}

/// `rd` under `lock` rendered on `targets` (render-target records of `c`),
/// each on its record's substrate, with the pieces `rd`'s site profile runs.
pub fn render(rd: &ResolvedDeployment, lock: &Lock, c: &Checked, targets: &[&str]) -> RenderSet {
    let cat = c.catalogue();
    let requests: Vec<Request> = targets
        .iter()
        .map(|t| {
            let record = TargetRecord::from_catalogue(&cat, "render-targets", t).unwrap_or_else(|| panic!("no render target {t}"));
            let renderer =
                pact_render::renderer(record.renderer.as_deref().unwrap_or_default()).unwrap_or_else(|| panic!("no renderer for {t}"));
            let substrate = record.substrate.as_deref().and_then(|s| TargetRecord::from_catalogue(&cat, "substrates", s));
            Request { target: (*t).to_string(), renderer, record, substrate, mode: None }
        })
        .collect();
    let profile: Vec<Piece> =
        rd.cluster.profile.as_ref().map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect()).unwrap_or_default();
    pact_render::render(rd, lock, &requests, &profile)
}

/// The render targets `c` records, by name, sorted.
pub fn targets(c: &Checked) -> Vec<String> {
    let mut v: Vec<String> = c.catalogue().subject("render-targets").map(|m| m.keys().cloned().collect()).unwrap_or_default();
    v.sort();
    v
}

/// The workspace at `path` (repository-relative), loaded as `pact check`
/// loads it; it must load.
pub fn workspace(path: &str) -> pact_doc::Node {
    let ws = utf8(repo().join(path));
    let mut d = pact_diag::Diagnostics::new();
    pact_loader::Loader::new(ws.clone()).load(&ws, &mut d).unwrap_or_else(|| panic!("{path} does not load:\n{}", d.render()))
}

/// What `pact demand` derives from `workspace` and the trace at `trace`
/// (repository-relative), for `agent` or for every agent.
pub fn demands(workspace: &pact_doc::Node, trace: &str, agent: Option<&str>) -> Vec<Demand> {
    let text = std::fs::read_to_string(repo().join(trace)).unwrap_or_else(|e| panic!("{trace}: {e}"));
    let t = pact_control::demand::read_trace(&text, trace).unwrap_or_else(|d| panic!("{d:?}"));
    pact_control::demand::derive(workspace, Some(&t), agent).unwrap_or_else(|r| panic!("{r:?}"))
}

/// A [`WorkspaceInput`] of `node` named `name`: its digest as `pact demand`
/// names it, and its demand.
pub fn workspace_input<'a>(name: &str, node: &'a pact_doc::Node, demands: Vec<Demand>) -> WorkspaceInput<'a> {
    WorkspaceInput { name: name.to_string(), node, digest: pact_doc::canonical::digest(node), demands }
}

/// The IR of deployment `name` of `c`, from its resolved form and lock alone
/// (no render, no observed state, no workspace).
pub fn ir(c: &Checked, name: &str) -> Ir {
    let (rd, lock) = compile(c, name);
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    pact_ir::build::build(&inputs)
}

/// An IR's JSON, pretty, as `pact ir --json` prints it.
pub fn print(ir: &Ir) -> String {
    serde_json::to_string_pretty(&ir.to_json()).unwrap()
}
