//! A catalogue in memory, re-checked and compiled, and what two compiles of
//! one deployment say of the change between them (S4).
//!
//! `evaluate` and `accept` lay a patch over the catalogue in memory (S3's
//! [`crate::rewrite::apply`]), check the result as `pact check` would
//! ([`pact_loader::serving::check_loaded`]), compile the deployment, and
//! compare the two compiles: the fields that differ and their change classes
//! (`spec/serving-change.yaml`, static — no observed state), and the gate
//! the eval table asks for on the two compile outputs
//! (`pact_control::gate`). Nothing is written: every catalogue here is a
//! value.
//!
//! A re-check is given no built-in model catalogue (the foundation's
//! signatures carry none), so a model only the built-in catalogue knows is
//! refused alike on both sides; only the errors a patch BRINGS refuse it
//! ([`new_errors`]).

use std::collections::{BTreeMap, BTreeSet};

use camino::Utf8PathBuf;
use pact_control::change::classes::ChangeTable;
use pact_control::change::{Class, Diff, FieldChange, RevisionRef};
use pact_control::gate::facts::{Found, anything_changed, facts};
use pact_control::gate::sides::Side;
use pact_control::gate::table::{Fact, Table};
use pact_control::gate::GateNeed as Need;
use pact_diag::{Diagnostics, Severity};
use pact_doc::Node;
use pact_loader::serving::lock::{self, Lock};
use pact_loader::serving::resolved::{self, ResolvedDeployment};
use pact_loader::serving::{Checked, Catalogue, bindings, check_loaded, resolve};
use pact_schema::Schema;

use super::Proposal;
use crate::Refusal;
use crate::ir::Obligation;
use crate::rewrite::Patch;

/// How a patch is laid over a catalogue: S3's [`crate::rewrite::apply`]
/// everywhere but this module's own unit tests.
pub(super) type Apply<'f> = &'f dyn Fn(&Node, &Patch) -> Result<Node, Refusal>;

/// The catalogue `catalogue` (as loaded: files named after a kind not yet
/// read as entries, or already read — the step is idempotent), checked in
/// memory against `schema`.
pub(super) fn recheck(catalogue: &Node, schema: &Schema) -> Checked {
    let root = catalogue
        .span
        .file
        .parent()
        .filter(|p| !p.as_str().is_empty())
        .map_or_else(|| Utf8PathBuf::from("."), |p| p.to_path_buf());
    check_loaded(&root, catalogue.clone(), Diagnostics::new(), schema, "")
}

/// The catalogue `catalogue` made ready to compile, in memory, without the
/// checks: its files read as entries and its packages merged into the
/// deployments that use them (as [`recheck`] does first), and nothing said
/// of it. For what only compiles — a prediction's two sides — never for
/// what decides whether a patch checks.
pub(super) fn prepare(catalogue: &Node, schema: &Schema) -> Checked {
    let mut node = catalogue.clone();
    pact_loader::kindfiles::read_as_catalogue_entries(&mut node, schema);
    let authored = node.clone();
    let mut diags = Diagnostics::new();
    resolve::merge_all(&mut node, schema, &mut diags);
    Checked { root: Utf8PathBuf::from("."), authored, merged: node, schema: schema.clone(), diags: Diagnostics::new() }
}

/// Deployment `name` of `checked`, compiled: with the lock it wrote when
/// `as_written` (as `pact compile` labels it), otherwise the lock it would be
/// given now (a patched deployment's old lock no longer holds).
pub(super) fn compile(checked: &Checked, name: &str, as_written: bool) -> Option<(ResolvedDeployment, Lock)> {
    let cat = checked.catalogue();
    let m = resolve::merged(&cat).into_iter().find(|m| !m.is_fixture && m.name == name)?;
    let now = lock::compute(&cat, &checked.authored, &m, &pact_render::compiler_id());
    let written = if as_written { lock::read(&m.node) } else { None };
    let rd = resolved::resolve(&cat, &m, written.as_ref()).ok()?;
    Some((rd, written.unwrap_or(now)))
}

/// The deployment `name` of an authored catalogue node, without `lock:` —
/// the document a patch lands as (`pact check --lock` writes its new lock).
pub(super) fn document(authored: &Node, name: &str) -> Option<String> {
    let mut d = authored.get("deployments")?.get(name)?.clone();
    if let Some(m) = d.as_map_mut() {
        m.shift_remove("lock");
    }
    serde_json::to_string_pretty(&d.to_json()).ok()
}

/// The deployment a patch changes: a deployment patch's target; any other
/// patch changes what `ir_deployment` compiles to, if anything.
pub(super) fn deployment_of<'p>(patch: &'p Patch, ir_deployment: &'p str) -> &'p str {
    if patch.into == crate::rewrite::Into::Deployment { &patch.target } else { ir_deployment }
}

/// The errors `patched` holds that `base` does not (counted, so an error the
/// patch repeats is still new), each as a refusal in the checker's words.
pub(super) fn new_errors(base: &Checked, patched: &Checked) -> Vec<Refusal> {
    let key = |d: &pact_diag::Diagnostic| (d.rule, d.message.clone());
    let mut was: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    for d in base.diags.items().iter().filter(|d| d.severity == Severity::Error) {
        *was.entry(key(d)).or_default() += 1;
    }
    let mut out = Vec::new();
    for d in patched.diags.items().iter().filter(|d| d.severity == Severity::Error) {
        match was.get_mut(&key(d)) {
            Some(n) if *n > 0 => *n -= 1,
            _ => out.push(Refusal::new(d.rule, d.message.clone(), "a patched catalogue that checks", "the patch brings this error", d.fix.clone())),
        }
    }
    out.sort_by(|a, b| (a.rule, &a.fact).cmp(&(b.rule, &b.fact)));
    out
}

/// Every field that differs between two compiles, sorted by path, with its
/// change class (`spec/serving-change.yaml`): the static diff of a patched
/// spec against its base, no observed state.
pub(super) fn changes(base: &ResolvedDeployment, patched: &ResolvedDeployment) -> Vec<FieldChange> {
    let table = ChangeTable::compiled();
    let was: BTreeMap<&str, (&serde_json::Value, &str)> = base.fields.iter().map(|f| (f.path.as_str(), (&f.value, f.bound_at.as_str()))).collect();
    let now: BTreeMap<&str, (&serde_json::Value, &str)> = patched.fields.iter().map(|f| (f.path.as_str(), (&f.value, f.bound_at.as_str()))).collect();
    let paths: BTreeSet<&str> = was.keys().chain(now.keys()).copied().collect();
    let mut out = Vec::new();
    for p in paths.into_iter().filter(|p| table.diffed(p)) {
        let (a, b) = (was.get(p), now.get(p));
        if a.map(|x| x.0) == b.map(|x| x.0) {
            continue;
        }
        let bound_at = b.or(a).map_or("start", |x| x.1);
        let pools = p.strip_prefix("pools.").and_then(|r| r.split('.').next()).map(|s| vec![s.to_string()]).unwrap_or_default();
        out.push(FieldChange {
            path: p.to_string(),
            running: a.map(|x| x.0.clone()),
            target: b.map(|x| x.0.clone()),
            bound_at: bound_at.to_string(),
            class: table.class_of(p, bound_at),
            pools,
        });
    }
    out
}

/// The change classes of `changes`, by their words, sorted.
pub(super) fn classes(changes: &[FieldChange]) -> Vec<String> {
    let set: BTreeSet<Class> = changes.iter().map(|c| c.class).collect();
    set.into_iter().map(|c| c.word().to_string()).collect()
}

/// What a rewrite's obligation alone asks of the gate (plan §4.4):
/// approximate → the full suite, dark; refines-within → the smoke subset;
/// exact → nothing.
pub(super) fn obligation_gate(o: Obligation) -> (Need, bool) {
    match o {
        Obligation::Approximate => (Need::Full, true),
        Obligation::RefinesWithin(_) => (Need::Smoke, false),
        Obligation::Exact => (Need::None, false),
    }
}

/// The gate `spec/serving-gate.yaml` asks for of the change from `base` to
/// `patched`, read off the two compile outputs (`pact_control::gate`'s facts
/// and table), with the reasons it gives.
pub(super) fn table_gate(base: &ResolvedDeployment, patched: &ResolvedDeployment, changes: &[FieldChange]) -> (Need, bool, Vec<String>) {
    let before = [Side::of(&base.to_json(), "base")];
    let after = Side::of(&patched.to_json(), "patched");
    let classes: BTreeSet<Class> = changes.iter().map(|c| c.class).collect();
    let diff = Diff {
        deployment: patched.deployment.clone(),
        target: RevisionRef::default(),
        running: vec![RevisionRef::default()],
        changes: changes.to_vec(),
        topology: classes.contains(&Class::T),
        classes,
        edges_added: Vec::new(),
        edges_removed: Vec::new(),
        units: Vec::new(),
        migrations: Vec::new(),
        drift: Vec::new(),
        refusals: Vec::new(),
    };
    let mut found: Vec<Found> = facts(&before, &after, &diff);
    let table = Table::compiled();
    if found.is_empty() && anything_changed(&before, &after, &diff) {
        found.push(Found { fact: Fact::CountsOrPlacementOnly, why: String::new() });
    }
    let set: BTreeSet<Fact> = found.iter().map(|f| f.fact).collect();
    table.need(&set)
}

/// The gate a proposal needs: the heavier of its obligation's and the
/// table's on the two compiles; dark when either at that weight says so.
pub(super) fn gate(obligation: Obligation, base: &ResolvedDeployment, patched: &ResolvedDeployment, changes: &[FieldChange]) -> (Need, bool) {
    let (a, a_dark) = obligation_gate(obligation);
    let (b, b_dark, _) = table_gate(base, patched, changes);
    let need = a.max(b);
    let dark = need != Need::None && ((a == need && a_dark) || (b == need && b_dark));
    (need, dark)
}

/// The obligation of the rewrite a proposal came from, read from the
/// catalogue's rewrite records (S3); a rewrite no record holds is
/// `approximate` (the schema's `absent-means`), never exact. A record the
/// reader does not hold is read as written (`obligation`, `within`).
pub(super) fn obligation_of(cat: &Catalogue, proposal: &Proposal) -> Obligation {
    let (records, _) = crate::rewrite::records(cat);
    if let Some(r) = records.iter().find(|r| r.name == proposal.rewrite) {
        return r.obligation;
    }
    // The record as written, when the reader does not hold it.
    let record = cat.root.get("rewrites").and_then(|r| r.get(&proposal.rewrite));
    let text = |k: &str| record.and_then(|r| r.get(k)).and_then(pact_loader::serving::text_of);
    text("obligation")
        .and_then(|w| Obligation::from_word(&w, text("within").and_then(|t| t.trim().parse().ok())))
        .unwrap_or(Obligation::Approximate)
}

/// The revision a verdict is filed under (`pact_control::gate::key`):
/// `<rd.revision.spec>@<lock digest>`.
pub(super) fn verdict_revision(rd: &ResolvedDeployment, lock: &Lock) -> String {
    pact_control::gate::key::revision(&rd.revision.spec, &lock.digest)
}

/// Whether a verdict of `cat` covers `revision` at `need` (and `dark` when
/// asked): filed under it, at that gate or a heavier one, and every
/// workspace it ran passed.
pub(super) fn covered(cat: &Catalogue, revision: &str, need: Need, dark: bool) -> bool {
    let weight = |g: &str| match g.trim() {
        "full" => Need::Full,
        "smoke" => Need::Smoke,
        _ => Need::None,
    };
    bindings::verdicts(cat).iter().any(|v| {
        v.revision.trim() == revision
            && weight(&v.gate) >= need
            && (!dark || v.dark)
            && !v.results.is_empty()
            && v.results.values().all(|r| r.passed)
    })
}
