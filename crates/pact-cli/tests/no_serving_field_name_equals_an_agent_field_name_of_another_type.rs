//! No serving field takes the name of an agent's field and gives it another
//! type (docs/102 §15, test 41).
//!
//! The hole. An agent's tree and a host's catalogue are read by the same
//! people and the same loader. A word that is one thing in `agent.yaml` and
//! another in `deployment.yaml` — `limits:` a set of ceilings in one and a
//! list of numbers in the other — is a word a reader has to look up twice,
//! and an importer or a renderer that matches on names maps one onto the
//! other. Each serving field is held to the `agent` group's field of the same
//! name: where both exist, the types agree, or the pair is a homonym decided
//! on purpose and listed below with the decision that made it.
//!
//! Types are compared as an author writes them: a list field takes one value
//! written alone, so `model: x` (text) and `model: [x]` (a list of text) are
//! the same word for the same thing.
//!
//! The homonyms, each decided:
//! - `uses` — docs/102 §5.2: a deployment's `uses:` lists the packages it is
//!   built from, as an agent's lists what it may use; both are what a part
//!   draws on, by name.
//! - `settings` — docs/101 §4.3: a pool's engine settings in neutral names,
//!   which the engine record maps; an agent's are the model's.
//! - `turns` — docs/101 §5.1: `expects.turns` is the load an agent's turns put
//!   on a deployment (`per-session`, `gap`), and `pact demand` writes it from
//!   the agent's own `turns`; the shared word is the seam.
//! - `needs` — docs/102 §15 test 32: a device is asked for by the facts it must
//!   have, as an agent asks for a model by what it needs; both are a
//!   requirement held against a catalogue (`actor.by-requirement`). Recorded
//!   in docs/102 §17.6 as a rename candidate for the owner.
//! - `limits` — docs/102 §6.3: a render target's `describe()` lists its
//!   `limits[]` (a name's longest length, a multi-node update that is a
//!   recreate), as an agent's `limits:` are the bounds it runs within; both
//!   are the bounds a part is held to, each read where it is written.
//!
//! Measured before this file: nothing compared the two vocabularies.
//!
//! Mutation, measured: docs/102 names the mutation "name the package check
//! list `checks:`". Today's `agent` group has no `checks:` (its check list is
//! `checked-by:`, a list of eval rules), so the mutation run here renames
//! `package.must-hold` to `checked-by` — the agent's own spelling — and the
//! test finds it; so does dropping `settings` from the decided homonyms.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pact_diag::Diagnostics;
use pact_schema::from_doc::schema_from_yaml;
use pact_schema::{Field, Schema, Ty};

/// The homonyms decided on purpose, with where each was decided.
const DECIDED: [(&str, &str); 5] = [
    ("uses", "docs/102 §5.2"),
    ("settings", "docs/101 §4.3"),
    ("turns", "docs/101 §5.1"),
    ("needs", "docs/102 §15 test 32"),
    ("limits", "docs/102 §6.3"),
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn real() -> String {
    std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap()
}

fn schema_of(text: &str) -> Schema {
    let mut diags = Diagnostics::new();
    let schema = schema_from_yaml(text, &mut diags);
    assert!(!diags.has_errors(), "spec/schema.yaml loads clean");
    schema
}

fn groups_in(ty: &Ty, out: &mut Vec<String>) {
    match ty {
        Ty::Group(g) => out.push(g.clone()),
        Ty::ListOf(inner) | Ty::MapOf(inner) => groups_in(inner, out),
        _ => {}
    }
}

fn closure(schema: &Schema, roots: Vec<String>, walk: &dyn Fn(&Field) -> bool) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo = roots;
    while let Some(g) = todo.pop() {
        if !seen.insert(g.clone()) {
            continue;
        }
        if let Some(group) = schema.group(&g) {
            for f in group.fields.iter().filter(|f| walk(f)) {
                groups_in(&f.ty, &mut todo);
            }
        }
    }
    seen
}

/// Every serving field, as `(<group>.<field>, field)`: the fields of groups
/// only a host's catalogue reaches, the `host-only:` fields, and the serving
/// fields added to `model` and `model-cost`.
fn serving_fields(schema: &Schema) -> Vec<(String, &Field)> {
    let mut host_roots = Vec::new();
    for g in schema.groups() {
        for f in g.fields.iter().filter(|f| f.host_only) {
            groups_in(&f.ty, &mut host_roots);
        }
    }
    let host = closure(schema, host_roots, &|_| true);
    let mut other_roots = Vec::new();
    for g in schema.groups().filter(|g| !host.contains(&g.name)) {
        for f in g.fields.iter().filter(|f| !f.host_only) {
            groups_in(&f.ty, &mut other_roots);
        }
    }
    let other = closure(schema, other_roots, &|f| !f.host_only);
    let added = ["model.parts", "model.checkpoint-precision", "model.facts", "model-cost.per"];
    let mut out = Vec::new();
    for g in schema.groups() {
        let whole = (host.contains(&g.name) && !other.contains(&g.name))
            || ["model-part", "quantity-prices"].contains(&g.name.as_str());
        for f in &g.fields {
            let path = format!("{}.{}", g.name, f.name);
            if whole || f.host_only || added.contains(&path.as_str()) {
                out.push((path, f));
            }
        }
    }
    out
}

/// A type as an author writes it: a list takes one value written alone.
fn as_written(ty: &Ty) -> &Ty {
    match ty {
        Ty::ListOf(inner) => as_written(inner),
        other => other,
    }
}

/// Every serving field whose name is an agent's field of another type, and
/// not a decided homonym.
fn clashes(schema: &Schema, decided: &[&str]) -> Vec<String> {
    let agent: BTreeMap<&str, &Field> = schema
        .group("agent")
        .expect("the agent group")
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    serving_fields(schema)
        .into_iter()
        .filter_map(|(path, f)| {
            let theirs = agent.get(f.name.as_str())?;
            (as_written(&theirs.ty) != as_written(&f.ty) && !decided.contains(&f.name.as_str())).then(|| {
                format!(
                    "{path} is {}, and an agent's `{}` is {}",
                    f.ty.describe(),
                    f.name,
                    theirs.ty.describe()
                )
            })
        })
        .collect()
}

fn decided() -> Vec<&'static str> {
    DECIDED.iter().map(|(name, _)| *name).collect()
}

#[test]
fn a_serving_field_named_as_an_agents_has_its_type_or_was_decided() {
    let schema = schema_of(&real());
    assert!(serving_fields(&schema).len() > 300, "the serving fields are found");
    let found = clashes(&schema, &decided());
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn every_decided_homonym_still_is_one() {
    // A decision that no longer decides anything is taken out, so the list
    // never grows into a list of exceptions nobody reads.
    let schema = schema_of(&real());
    for (name, why) in DECIDED {
        let others: Vec<&str> = decided().into_iter().filter(|n| *n != name).collect();
        assert!(
            !clashes(&schema, &others).is_empty(),
            "`{name}` ({why}) no longer clashes with an agent's field; take it out of the list"
        );
    }
}

#[test]
fn the_package_check_list_named_as_an_agents_is_found() {
    let text = real();
    let anchor = "      must-hold:\n        type: list of group:atom\n";
    assert!(text.contains(anchor), "`package.must-hold` is a list of relation atoms");
    let mutated = text.replacen(anchor, "      checked-by:\n        type: list of group:atom\n", 1);
    let found = clashes(&schema_of(&mutated), &decided());
    assert!(found.iter().any(|c| c.starts_with("package.checked-by")), "{found:?}");
}
