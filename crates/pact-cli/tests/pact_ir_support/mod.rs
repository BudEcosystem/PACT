//! Shared by slice S1's tests of the optimiser IR (phases 5-6): the worked
//! catalogue with `tests/trees/serving-ir` laid over a copy of it, every
//! deployment and package fixture of a catalogue built into its IR in
//! memory, and the IR of one deployment with what it was built from.
//!
//! Each test file uses it with `mod pact_ir_support;` beside `mod
//! serving_support;` (whose `fresh`, `copy_tree` and `repo` it reads).
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use camino::Utf8PathBuf;
use pact_ir::build::{Inputs, build};
use pact_ir::ir::Ir;
use pact_loader::serving::Checked;
use pact_loader::serving::lock::{Lock, compute};
use pact_loader::serving::resolved::ResolvedDeployment;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A copy of `examples/serving` with `tests/trees/serving-ir` laid over it,
/// in a folder of its own.
pub fn ir_tree(fresh: impl Fn(&str) -> PathBuf, copy: impl Fn(&Path, &Path)) -> PathBuf {
    let dir = fresh("serving-ir");
    copy(&repo().join("examples/serving"), &dir);
    copy(&repo().join("tests/trees/serving-ir"), &dir);
    dir
}

/// The catalogue at `root`, loaded and checked as `pact check` does; it must
/// be clean.
pub fn checked(root: &Path) -> Checked {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let root = Utf8PathBuf::from_path_buf(root.to_path_buf()).unwrap();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// One built deployment (or package fixture).
pub struct Built {
    pub name: String,
    pub fixture: bool,
    pub rd: ResolvedDeployment,
    pub lock: Lock,
    pub ir: Ir,
}

/// Every deployment and package fixture of `c` that resolves, built from its
/// resolved form and the lock it would be given now.
pub fn every(c: &Checked) -> Vec<Built> {
    let cat = c.catalogue();
    let mut out = Vec::new();
    for m in pact_loader::serving::resolve::merged(&cat) {
        let Ok(rd) = pact_loader::serving::resolved::resolve(&cat, &m, None) else {
            continue;
        };
        let lock = compute(&cat, &c.authored, &m, &pact_render::compiler_id());
        let mut inputs = Inputs::new(c.catalogue(), &rd);
        inputs.lock = Some(&lock);
        let ir = build(&inputs);
        out.push(Built { name: m.name.clone(), fixture: m.is_fixture, rd: rd.clone(), lock: lock.clone(), ir });
    }
    out
}

/// The deployment `name` of `c`, built.
pub fn one(c: &Checked, name: &str) -> Built {
    every(c).into_iter().find(|b| !b.fixture && b.name == name).unwrap_or_else(|| panic!("no deployment {name}"))
}
