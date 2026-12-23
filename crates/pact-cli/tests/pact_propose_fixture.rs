//! Shared by slice S4's tests (phases 5-6), each of which includes it with
//! `#[path = "pact_propose_fixture.rs"] mod fixture;`: the optimiser's tree
//! (`tests/trees/serving-optimiser`) laid over a copy of the worked
//! catalogue, its observed state written for the revision the deployment
//! compiles to now, the `pact` binary, and the library's view of the same
//! catalogue (its IR, its compiled revision, hand-made candidates).
//!
//! Compiled on its own too (every file here is a test crate); it holds no
//! test.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use camino::{Utf8Path, Utf8PathBuf};
use pact_ir::build::{Inputs, build};
use pact_ir::ir::{Ir, Level, Obligation};
use pact_ir::optimise::{Evidence, Revision};
use pact_ir::rewrite::{Candidate, Into, Patch, Verdict};
use pact_loader::serving::Checked;
use pact_loader::serving::lock::{self, Lock};
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::Value;

/// The fixture's deployment.
pub const DEPLOYMENT: &str = "tuned-chat";

pub fn repo() -> PathBuf {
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

/// One copy of the fixture: its folder, the deployment's folder in it, and
/// the observed state written for its revision.
pub struct Fixture {
    pub root: PathBuf,
    pub deployment: PathBuf,
    pub observed: PathBuf,
}

impl Fixture {
    pub fn dep(&self) -> String {
        self.deployment.to_string_lossy().into_owned()
    }

    pub fn obs(&self) -> String {
        self.observed.to_string_lossy().into_owned()
    }

    pub fn utf8(&self) -> Utf8PathBuf {
        Utf8PathBuf::from_path_buf(self.root.clone()).unwrap()
    }

    /// The deployment's file as it stands.
    pub fn deployment_text(&self) -> String {
        std::fs::read_to_string(self.deployment.join("deployment.yaml")).unwrap()
    }

    /// The observed state written again for the revision the catalogue's
    /// deployment compiles to now.
    pub fn observe_again(&self) {
        let c = checked(&self.utf8());
        let (_, lock) = compile(&c);
        let template = std::fs::read_to_string(repo().join("tests/trees/serving-optimiser/observed/busy.yaml")).unwrap();
        std::fs::write(&self.observed, template.replace("REVISION", &lock.short())).unwrap();
    }
}

/// A fresh copy of `examples/serving` with the optimiser's tree over it.
pub fn fixture(label: &str) -> Fixture {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("pact-optimiser-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&root);
    copy(&repo().join("examples/serving"), &root);
    copy(&repo().join("tests/trees/serving-optimiser"), &root);
    let f = Fixture { deployment: root.join("deployments").join(DEPLOYMENT), observed: root.join("observed/busy.yaml"), root };
    f.observe_again();
    f
}

/// What one run of `pact` said.
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("{e}: {}\n{}", self.stdout, self.stderr))
    }
}

/// `pact propose <args…>` from the repository.
pub fn propose(args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_pact")).arg("propose").args(args).current_dir(repo()).output().unwrap();
    Run {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// `pact propose <deployment> --observed <its state> <args…> --json`, read.
pub fn proposals(f: &Fixture, args: &[&str]) -> Value {
    let (dep, obs) = (f.dep(), f.obs());
    let mut all = vec![dep.as_str(), "--observed", obs.as_str()];
    all.extend_from_slice(args);
    all.push("--json");
    let run = propose(&all);
    assert_eq!(run.code, 0, "{}", run.stderr);
    run.json()
}

/// The proposal of `rewrite` in `pact propose --json`'s output.
pub fn proposal<'v>(out: &'v Value, rewrite: &str) -> &'v Value {
    out["proposals"].as_array().unwrap().iter().find(|p| p["rewrite"] == rewrite).unwrap_or_else(|| panic!("no proposal of {rewrite}: {out:#}"))
}

/// `<spec>@<lock>` of a `base` or `head` object.
pub fn key_text(k: &Value) -> String {
    format!("{}@{}", k["spec"].as_str().unwrap(), k["lock"].as_str().unwrap_or("unlocked"))
}

// ---------------------------------------------------------------------------
// The library's view.

pub fn schema() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    pact_schema::from_doc::schema_from_yaml(&text, &mut d)
}

/// The catalogue at `root`, checked; it must be clean.
pub fn checked(root: &Utf8Path) -> Checked {
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(root, &schema(), &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// The deployment compiled as `pact compile` labels it (it writes no lock).
pub fn compile(c: &Checked) -> (ResolvedDeployment, Lock) {
    let cat = c.catalogue();
    let m = pact_loader::serving::resolve::merged(&cat).into_iter().find(|m| !m.is_fixture && m.name == DEPLOYMENT).unwrap();
    let lock = lock::compute(&cat, &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap_or_else(|d| panic!("{d:?}"));
    (rd, lock)
}

/// The IR `pact propose` builds of the deployment with no other input.
pub fn ir(c: &Checked) -> Ir {
    let (rd, lock) = compile(c);
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    build(&inputs)
}

/// The deployment's revision as it stands: what a base's fields are.
pub fn revision(c: &Checked) -> Revision {
    let (rd, lock) = compile(c);
    Revision::of(&rd, Some(&lock))
}

pub fn evidence(c: &Checked) -> Evidence<'_> {
    Evidence { catalogue: &c.authored, cat: c.catalogue() }
}

/// A candidate made by hand: `rewrite` at `level`, its patch `body` written
/// into `target`.
pub fn candidate(rewrite: &str, level: Level, into: Into, target: &str, body: Value) -> Candidate {
    Candidate {
        id: format!("{rewrite}@{DEPLOYMENT}#work/write-answer"),
        rewrite: rewrite.into(),
        node: format!("{DEPLOYMENT}#work/write-answer"),
        level,
        bindings: Default::default(),
        conditions: vec![("metric queue-depth mean over 1h more-than 8".to_string(), Verdict::Holds)],
        patch: Patch::new(into, target, body),
        obligation: Obligation::Exact,
    }
}
