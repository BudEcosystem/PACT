//! Ranking candidates into proposals (S4; docs/102 §7.5 `propose`).
//!
//! In order, for an IR the consumer reads ([`crate::ir::admit`] with
//! [`super::reads_of`] — this build's namespaces and every plugin namespace
//! the catalogue registers; one it does not read proposes nothing):
//!
//! 1. A candidate whose patch changes a choice with no legal alternative to
//!    what was chosen proposes nothing (there is nothing to move to).
//! 2. Its **base** is the IR's key; its **level** the candidate's; who merges
//!    it is the `proposal-targets:` row of (level, what the patch is written
//!    into) ([`super::target_of`]).
//! 3. Its **predictions** come from the named predictors only
//!    ([`crate::predict::delta`], on the IR of the catalogue with the patch
//!    laid over it, in memory); a prediction naming no predictor of
//!    `spec/serving-ir.yaml` is dropped. Nothing predicted: none, and
//!    `fidelity: unknown`.
//! 4. It is **auto-accepted** only when written into a deployment, at a level
//!    whose row says `tuned-and-free`, and EVERY path it writes is decided
//!    `tuned` (inside its range) or `free` (its promise predicted to worsen by
//!    at most its margin) in the base. Then `merged-by` says `auto`.
//! 5. It **assumes** the conditions it was found under, as written, and what
//!    each bound name was read from.
//! 6. Its **worth** is the predicted saving of the objective as a share of
//!    the figure before (the first term; with weights, the weighted sum), when
//!    both are known. A known worth below `revision.worth-it-over` (or
//!    `worth-it-over-default`) is not put to its owner; neither is a patch the
//!    ledger holds back at `now` for this base and load envelope.
//! 7. **Rank**: by the objective's terms in order (with weights, their
//!    weighted sum) — the most saved first, an unknown term after every known
//!    one — ties by id.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use pact_control::Tick;
use pact_loader::serving::Catalogue;
use serde_json::Value;

use super::compiled::{self, Apply};
use super::fields::{self, middle};
use super::{Ledger, MergedBy, Objective, Prediction, Proposal, Revision, Term, load_of, names_a_predictor, targets, worth_it_over};
use crate::build::{Inputs, build};
use crate::ir::{Ir, admit};
use crate::rewrite::{Candidate, Into};

pub(super) fn propose(ir: &Ir, cat: &Catalogue, candidates: &[Candidate], objective: &Objective, ledger: &Ledger, now: Tick) -> Vec<Proposal> {
    propose_with(ir, cat, candidates, objective, ledger, now, &crate::rewrite::apply)
}

/// The base as the optimiser compares it: its revision (fields and
/// decisions), and the IR its predictions start from, rebuilt from the same
/// inputs the patched side is (the resolved deployment and its lock), so
/// the two differ only by the patch.
struct Base {
    revision: Option<Revision>,
    ir: Option<Ir>,
}

pub(super) fn propose_with(
    ir: &Ir,
    cat: &Catalogue,
    candidates: &[Candidate],
    objective: &Objective,
    ledger: &Ledger,
    now: Tick,
    apply: Apply,
) -> Vec<Proposal> {
    if !admit(ir, &super::reads_of(cat)).is_empty() || candidates.is_empty() {
        return Vec::new();
    }
    let checked = compiled::prepare(cat.root, cat.schema);
    let compiled_base = compiled::compile(&checked, &ir.deployment, false);
    let base = Base {
        revision: compiled_base.as_ref().map(|(rd, lock)| Revision::of(rd, Some(lock))),
        ir: compiled_base.as_ref().map(|(rd, lock)| {
            let mut inputs = Inputs::new(checked.catalogue(), rd);
            inputs.lock = Some(lock);
            build(&inputs)
        }),
    };
    let terms = terms(objective, base.revision.as_ref());
    let before_all: Vec<Prediction> = match &base.ir {
        Some(b) => crate::predict::predict(&checked.catalogue(), b, &terms).into_iter().filter(names_a_predictor).collect(),
        None => Vec::new(),
    };
    let befores: BTreeMap<String, Prediction> = by_term(before_all.clone());
    let floor = worth_it_over(cat, &ir.deployment);
    let (records, _) = crate::rewrite::records(cat);
    // An IR its own invariants refuse proposes nothing that lands alone:
    // every proposal on it goes to a person, who sees the refusals.
    let ir_refused = !ir.refusals.is_empty();

    let mut out: Vec<(Vec<Option<f64>>, Proposal)> = Vec::new();
    for c in candidates {
        if changes_a_choice_with_nowhere_to_go(ir, c) {
            continue;
        }
        let paths = fields::paths(&c.patch.body);
        // A patch that writes no field is an IR-only rewrite: nothing could
        // roll it back or explain it.
        if paths.is_empty() {
            continue;
        }
        let side = patched_side(&checked, &c.patch, ir, apply);
        // A deployment patch whose patched deployment is the base's changes
        // nothing: no proposal.
        if c.patch.into == Into::Deployment
            && let (Some((rd, _, _)), Some(rev)) = (&side, &base.revision)
            && rd.digest() == rev.key.spec
        {
            continue;
        }
        let delta_all: Vec<Prediction> = match (&base.ir, &side) {
            (Some(before), Some((_, _, after))) if !terms.is_empty() => {
                crate::predict::delta(before, &after.1, &after.0.catalogue(), &terms).into_iter().filter(names_a_predictor).collect()
            }
            _ => Vec::new(),
        };
        let deltas = by_term(delta_all.clone());
        let (margin_befores, margin_deltas) = margins(&before_all, &delta_all, &paths);
        let mut merged_by = targets::target_of(c.level, c.patch.into);
        match &mut merged_by {
            MergedBy::AgentOwner { workspace } => workspace.clone_from(&c.patch.target),
            MergedBy::FieldOwner { paths: p } => p.clone_from(&paths),
            MergedBy::PlatformTeam | MergedBy::Auto => {}
        }
        let auto_accept = !ir_refused
            && c.patch.into == Into::Deployment
            && c.patch.target == ir.deployment
            && targets::may_auto_accept(c.level, c.patch.into)
            && base.revision.as_ref().is_some_and(|rev| {
                paths.iter().all(|p| {
                    fields::blockers(rev, p, fields::written(&c.patch.body, p).as_ref(), Some((&margin_befores, &margin_deltas))).is_empty()
                })
            });
        if auto_accept {
            merged_by = MergedBy::Auto;
        }
        let key = score(objective, &deltas);
        let worth = worth(objective, &befores, &deltas);
        if worth.is_some_and(|w| w < floor) {
            continue;
        }
        let base_key = base_of(ir, &c.patch);
        let load = load_of(cat, &c.patch, &ir.deployment);
        if super::ledger::held_until(ledger, &base_key.text(), &c.patch.digest, &load, now).is_some() {
            continue;
        }
        let mut fidelities: Vec<String> = deltas.values().map(|p| p.fidelity.clone()).filter(|f| !f.trim().is_empty()).collect();
        fidelities.sort();
        fidelities.dedup();
        let mut predicted: Vec<Prediction> = deltas.into_values().collect();
        predicted.sort_by(|a, b| (&a.term, &a.model).cmp(&(&b.term, &b.model)));
        out.push((
            key,
            Proposal {
                id: proposal_id(&c.id, &c.patch.digest, &base_key),
                candidate: c.id.clone(),
                rewrite: c.rewrite.clone(),
                level: c.level,
                patch: c.patch.clone(),
                base: base_key.clone(),
                predicted,
                fidelity: if fidelities.is_empty() { "unknown".to_string() } else { fidelities.join(", ") },
                assumes: assumes(c, records.iter().find(|r| r.name == c.rewrite).map(|r| &r.binds)),
                merged_by,
                auto_accept,
                rank: 0,
                worth,
            },
        ));
    }
    out.sort_by(|(ka, a), (kb, b)| compare(ka, kb).then_with(|| a.id.cmp(&b.id)));
    out.dedup_by(|(_, a), (_, b)| a.id == b.id);
    out.into_iter()
        .enumerate()
        .map(|(i, (_, mut p))| {
            p.rank = i + 1;
            p
        })
        .collect()
}

/// The first twelve hex digits of a digest.
fn short(digest: &str) -> String {
    digest.strip_prefix("sha256:").unwrap_or(digest).chars().take(12).collect()
}

/// A proposal's id: `<candidate>#<patch 12 hex>@<base 12 hex>` — the base
/// in it (the first twelve hex digits of `sha256:` over [`Key::text`] of the
/// base), so an id reviewed against one revision names no proposal of
/// another.
pub(super) fn proposal_id(candidate: &str, patch: &str, base: &crate::ir::Key) -> String {
    format!("{candidate}#{}@{}", short(patch), base_short(base))
}

/// The twelve hex digits a proposal id names its base by.
pub(super) fn base_short(base: &crate::ir::Key) -> String {
    short(&pact_loader::serving::resolved::json::digest_of(&Value::String(base.text())))
}

/// The base a patch is proposed against: the revision the IR is of (its
/// spec and lock, no other input), and for a binding or workspace patch
/// the digest of the workspace it was made against too, so a patch made
/// against an older workspace is never taken for one of the current.
pub(super) fn base_of(ir: &Ir, patch: &crate::rewrite::Patch) -> crate::ir::Key {
    let mut key = ir.key.revision();
    if matches!(patch.into, Into::Binding | Into::Workspace) {
        key.inputs = workspace_digest(ir);
    }
    key
}

/// The digest of the workspace the IR's L0 is of (its workspace node).
pub(super) fn workspace_digest(ir: &Ir) -> Option<String> {
    ir.nodes
        .iter()
        .filter(|n| n.level == crate::ir::Level::L0)
        .filter_map(|n| n.provenance.reference.as_ref())
        .find(|r| r.path.is_empty())
        .map(|r| r.digest.clone())
}

/// Each term's margin: of the predictions of `deltas` whose predictor
/// READS a path the patch writes (`spec/serving-ir.yaml` `reads-fields:`),
/// the worst — one that says no high is the worst of all, since an unknown
/// never passes — with the same predictor's figure before. A move of 0 from
/// a predictor that never reads what the patch writes is no prediction of
/// it, and holds no margin.
pub(super) fn margins(befores: &[Prediction], deltas: &[Prediction], paths: &[String]) -> (BTreeMap<String, Prediction>, BTreeMap<String, Prediction>) {
    let rows = crate::ir::predictors();
    let reads = |p: &Prediction| rows.iter().any(|r| r.model() == p.model.trim() && r.reads_any(paths));
    let mut worst: BTreeMap<String, Prediction> = BTreeMap::new();
    let mut ds: Vec<&Prediction> = deltas.iter().filter(|p| reads(p)).collect();
    ds.sort_by(|a, b| (&a.term, &a.model).cmp(&(&b.term, &b.model)));
    for d in ds {
        let worse = match worst.get(&d.term) {
            None => true,
            Some(w) => match (w.high, d.high) {
                (None, _) => false,
                (Some(_), None) => true,
                (Some(a), Some(b)) => b > a,
            },
        };
        if worse {
            worst.insert(d.term.clone(), d.clone());
        }
    }
    let before: BTreeMap<String, Prediction> = worst
        .values()
        .filter_map(|d| befores.iter().find(|b| b.term == d.term && b.model == d.model).map(|b| (d.term.clone(), b.clone())))
        .collect();
    (before, worst)
}

/// The objective's terms and the promise each `free` decision of the base is
/// chosen for (to hold its margin), sorted, once each.
pub(super) fn terms(objective: &Objective, base: Option<&Revision>) -> Vec<Term> {
    let mut t: Vec<Term> = objective.minimise.clone();
    if let Some(rev) = base {
        for d in rev.decided.values() {
            if d.get("how").and_then(Value::as_str) == Some("free")
                && let Some(word) = d.get("for").and_then(Value::as_str)
                && let Some(term) = Term::from_word(&format!("latency:{word}"))
            {
                t.push(term);
            }
        }
    }
    t.sort();
    t.dedup();
    t
}

/// Predictions by their term's word: the first of each, from a named
/// predictor only.
fn by_term(ps: Vec<Prediction>) -> BTreeMap<String, Prediction> {
    let mut out = BTreeMap::new();
    let mut ps: Vec<Prediction> = ps.into_iter().filter(names_a_predictor).collect();
    ps.sort_by(|a, b| (&a.term, &a.model).cmp(&(&b.term, &b.model)));
    for p in ps {
        out.entry(p.term.clone()).or_insert(p);
    }
    out
}

/// The deployment with the patch laid over the catalogue in memory: its
/// resolved form, its lock, and the patched catalogue with the IR built from
/// them (as the base's is). `None` when the patch does not lay over, or the
/// deployment does not compile with it.
#[allow(clippy::type_complexity)]
fn patched_side(
    checked: &pact_loader::serving::Checked,
    patch: &crate::rewrite::Patch,
    ir: &Ir,
    apply: Apply,
) -> Option<(pact_loader::serving::resolved::ResolvedDeployment, pact_loader::serving::lock::Lock, (pact_loader::serving::Checked, Ir))> {
    let patched = apply(&checked.merged, patch).ok()?;
    let after = compiled::prepare(&patched, &checked.schema);
    let (rd, lock) = compiled::compile(&after, compiled::deployment_of(patch, &ir.deployment), false)?;
    let mut inputs = Inputs::new(after.catalogue(), &rd);
    inputs.lock = Some(&lock);
    let built = build(&inputs);
    Some((rd, lock, (after, built)))
}

/// The margins ([`margins`]) of `patch` on deployment `deployment` of the
/// catalogue `catalogue` (as loaded) for the promises `terms`: both sides
/// built and predicted as `propose` builds them. Empty maps when either side
/// does not compile (an unknown never passes).
#[allow(clippy::type_complexity)]
pub(super) fn margins_at(
    catalogue: &pact_doc::Node,
    schema: &pact_schema::Schema,
    deployment: &str,
    patch: &crate::rewrite::Patch,
    terms: &[Term],
    apply: Apply,
) -> (BTreeMap<String, Prediction>, BTreeMap<String, Prediction>) {
    let checked = compiled::prepare(catalogue, schema);
    let Some((rd, lock)) = compiled::compile(&checked, deployment, false) else {
        return (BTreeMap::new(), BTreeMap::new());
    };
    let mut inputs = Inputs::new(checked.catalogue(), &rd);
    inputs.lock = Some(&lock);
    let before = build(&inputs);
    let Some((_, _, (after, after_ir))) = patched_side(&checked, patch, &before, apply) else {
        return (BTreeMap::new(), BTreeMap::new());
    };
    let befores: Vec<Prediction> = crate::predict::predict(&checked.catalogue(), &before, terms).into_iter().filter(names_a_predictor).collect();
    let deltas: Vec<Prediction> = crate::predict::delta(&before, &after_ir, &after.catalogue(), terms).into_iter().filter(names_a_predictor).collect();
    margins(&befores, &deltas, &fields::paths(&patch.body))
}

/// Whether the candidate changes a choice of the IR (at its node, or the
/// `decided:` path that writes it) that has no legal alternative besides
/// what is chosen.
fn changes_a_choice_with_nowhere_to_go(ir: &Ir, c: &Candidate) -> bool {
    let paths = fields::paths(&c.patch.body);
    ir.choices.iter().any(|ch| {
        let writes = ch.at == c.node
            || ch.decided.as_deref().is_some_and(|d| {
                let d = d.strip_prefix("decided.").unwrap_or(d);
                c.patch.into == Into::Deployment && paths.iter().any(|p| fields::overlaps(p, d))
            });
        writes && !ch.alternatives.iter().any(|a| a.legal && Some(a.index) != ch.chosen)
    })
}

/// The conditions as written and each bound name's source and value.
fn assumes(c: &Candidate, binds: Option<&BTreeMap<String, String>>) -> Vec<String> {
    let mut out: Vec<String> = c.conditions.iter().map(|(text, _)| text.clone()).collect();
    for (name, value) in &c.bindings {
        let value = match value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        match binds.and_then(|b| b.get(name)) {
            Some(source) => out.push(format!("bind {name} = {source} ({value})")),
            None => out.push(format!("bind {name} = {value}")),
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The ranking key: each objective term's predicted move (the middle of its
/// range), in order; with weights, one weighted sum of the weighted terms.
fn score(objective: &Objective, deltas: &BTreeMap<String, Prediction>) -> Vec<Option<f64>> {
    let mid = |t: &Term| deltas.get(&t.word()).and_then(middle);
    if objective.weights.is_empty() {
        return objective.minimise.iter().map(mid).collect();
    }
    let weighted: Option<f64> = objective
        .minimise
        .iter()
        .filter_map(|t| objective.weights.get(&t.word()).map(|w| mid(t).map(|m| m * w)))
        .sum();
    vec![weighted]
}

/// The predicted saving as a share of the objective's figure before.
fn worth(objective: &Objective, befores: &BTreeMap<String, Prediction>, deltas: &BTreeMap<String, Prediction>) -> Option<f64> {
    let pair = |t: &Term| Some((befores.get(&t.word()).and_then(middle)?, deltas.get(&t.word()).and_then(middle)?));
    let (before, delta) = if objective.weights.is_empty() {
        pair(objective.minimise.first()?)?
    } else {
        let mut sums = (0.0, 0.0);
        let mut any = false;
        for t in &objective.minimise {
            if let Some(w) = objective.weights.get(&t.word()) {
                let (b, d) = pair(t)?;
                sums = (sums.0 + w * b, sums.1 + w * d);
                any = true;
            }
        }
        if !any {
            return None;
        }
        sums
    };
    (before > 0.0).then(|| -delta / before)
}

/// Known before unknown, then the smaller move (the larger saving) first,
/// term by term.
fn compare(a: &[Option<f64>], b: &[Option<f64>]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = match (x, y) {
            (Some(x), Some(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(term: &str, mid: f64) -> Prediction {
        Prediction { term: term.into(), low: Some(mid), high: Some(mid), unit: "u".into(), model: "memory-bandwidth-bound@1".into(), fidelity: "bound".into() }
    }

    /// Mutation, measured: ranking an unknown term before a known one fails
    /// this test.
    #[test]
    fn the_objective_ranks_the_most_saved_first_and_unknown_last() {
        let o = Objective { minimise: vec![Term::Cost, Term::Energy], weights: BTreeMap::new() };
        let saves_more: BTreeMap<String, Prediction> = [("cost".into(), p("cost", -5.0))].into();
        let saves_less: BTreeMap<String, Prediction> = [("cost".into(), p("cost", -1.0))].into();
        let unknown: BTreeMap<String, Prediction> = BTreeMap::new();
        let mut keys = [score(&o, &unknown), score(&o, &saves_less), score(&o, &saves_more)];
        keys.sort_by(|a, b| compare(a, b));
        assert_eq!(keys[0][0], Some(-5.0));
        assert_eq!(keys[1][0], Some(-1.0));
        assert_eq!(keys[2][0], None, "unknown last");
        let befores: BTreeMap<String, Prediction> = [("cost".into(), p("cost", 10.0))].into();
        assert_eq!(worth(&o, &befores, &saves_more), Some(0.5));
        assert_eq!(worth(&o, &BTreeMap::new(), &saves_more), None, "no figure before, no share");
        let w = Objective { minimise: vec![Term::Cost, Term::Energy], weights: [("energy".to_string(), 2.0)].into() };
        let energy: BTreeMap<String, Prediction> = [("energy".into(), p("energy", -1.0)), ("cost".into(), p("cost", -9.0))].into();
        assert_eq!(score(&w, &energy), vec![Some(-2.0)], "only the weighted terms count, by their weight");
    }

    /// Mutation, measured: dropping the `names_a_predictor` filter from
    /// `by_term` fails this test.
    #[test]
    fn a_prediction_of_no_listed_predictor_is_dropped() {
        let mut guess = p("cost", -1.0);
        guess.model = "a-guess@1".into();
        let kept = by_term(vec![guess, p("energy", -2.0)]);
        assert_eq!(kept.keys().collect::<Vec<_>>(), vec!["energy"]);
    }
}
