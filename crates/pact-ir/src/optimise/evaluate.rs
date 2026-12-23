//! A proposal's cost, transition, measure plan and gate (S4; docs/102 §7.5
//! `cost`, `measure`, `gate`).
//!
//! The patch is laid over the catalogue in memory (S3's apply), the result
//! checked as `pact check` would, and the deployment compiled on both sides:
//!
//! - **refusals**: the errors the patch brings ([`super::compiled::new_errors`]),
//!   a deployment it makes research, and the refusals of the IR's own
//!   invariants the patched IR holds and the base's does not
//!   ([`new_ir_refusals`]); a patch refused is evaluated no further, and its
//!   gate is the most a gate could ask (full, dark), so it is never taken
//!   for a cheap one;
//! - **transition**: the change classes of the fields that differ
//!   (`spec/serving-change.yaml`, static — no observed state);
//! - **gate**: the rewrite's obligation (approximate → full, dark;
//!   refines-within → smoke; exact → none) or what the eval table asks of
//!   the two compile outputs, whichever is heavier. A binding or workspace
//!   patch changes no deployment: its gate is the bound workspace's own run,
//!   `key` (`spec/serving-gate.yaml`'s word) — but one that serves a loop
//!   (`served-as`) is gated at its rewrite's obligation, since the served
//!   form answers otherwise than the agent's own loop;
//! - **cost**: how the IR's demand moves, term by term ([`demand_delta`]);
//! - **measure**: the plan a measurement would follow — the load envelope,
//!   the harness the deployment was measured with, how many samples
//!   (`revision.at-least-samples`, else the site's `min-suite-cases`, else
//!   the gate table's minimum), and synthetic traffic only.
//!
//! Nothing is measured, gated or written here: each is a plan.

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::ResolvedDeployment;

use super::compiled::{self, Apply};
use super::{A_PATCH_THAT_DOES_NOT_CHECK, Evaluation, MeasurePlan, Proposal, load_envelope};
use crate::Refusal;
use crate::build::{Inputs, build};
use crate::ir::{DemandVector, Figure, FigureProvenance, Ir, ProvenanceKind, admit};
use crate::rewrite::Into;

pub(super) fn evaluate(ir: &Ir, cat: &Catalogue, catalogue: &Node, proposal: &Proposal) -> Evaluation {
    evaluate_with(ir, cat, catalogue, proposal, &crate::rewrite::apply)
}

pub(super) fn evaluate_all(ir: &Ir, cat: &Catalogue, catalogue: &Node, proposals: &[Proposal]) -> Vec<Evaluation> {
    let mut base = BaseSide::new(catalogue, cat);
    proposals.iter().map(|p| evaluate_against(ir, cat, catalogue, p, &mut base, &crate::rewrite::apply)).collect()
}

pub(super) fn evaluate_with(ir: &Ir, cat: &Catalogue, catalogue: &Node, proposal: &Proposal, apply: Apply) -> Evaluation {
    let mut base = BaseSide::new(catalogue, cat);
    evaluate_against(ir, cat, catalogue, proposal, &mut base, apply)
}

/// The base side of every evaluation of one catalogue, worked out once:
/// the catalogue re-checked, and each deployment compiled and its IR built
/// from the resolved deployment and lock alone (as the patched side's is).
struct BaseSide {
    checked: pact_loader::serving::Checked,
    compiled: BTreeMap<String, Option<(ResolvedDeployment, pact_loader::serving::lock::Lock, Ir)>>,
}

impl BaseSide {
    fn new(catalogue: &Node, cat: &Catalogue) -> BaseSide {
        BaseSide { checked: compiled::recheck(catalogue, cat.schema), compiled: BTreeMap::new() }
    }

    fn of(&mut self, name: &str) -> Option<&(ResolvedDeployment, pact_loader::serving::lock::Lock, Ir)> {
        if !self.compiled.contains_key(name) {
            let c = compiled::compile(&self.checked, name, false).map(|(rd, lock)| {
                let ir = ir_of(&self.checked, &rd, &lock);
                (rd, lock, ir)
            });
            self.compiled.insert(name.to_string(), c);
        }
        self.compiled.get(name).and_then(Option::as_ref)
    }
}

fn ir_of(c: &pact_loader::serving::Checked, rd: &ResolvedDeployment, lock: &pact_loader::serving::lock::Lock) -> Ir {
    let mut inputs = Inputs::new(c.catalogue(), rd);
    inputs.lock = Some(lock);
    build(&inputs)
}

fn evaluate_against(ir: &Ir, cat: &Catalogue, catalogue: &Node, proposal: &Proposal, base: &mut BaseSide, apply: Apply) -> Evaluation {
    let name = compiled::deployment_of(&proposal.patch, &ir.deployment).to_string();
    let mut e = Evaluation {
        proposal: proposal.id.clone(),
        cost: DemandVector::default(),
        transition: Vec::new(),
        gate: "full".to_string(),
        dark: true,
        measure: measure(cat, &name, None),
        refusals: Vec::new(),
    };
    let not_read = admit(ir, &super::reads_of(cat));
    if !not_read.is_empty() {
        e.refusals = not_read;
        return e;
    }
    let patched = match apply(catalogue, &proposal.patch) {
        Ok(n) => n,
        Err(r) => {
            e.refusals.push(r);
            return e;
        }
    };
    let after = compiled::recheck(&patched, cat.schema);
    let brought = compiled::new_errors(&base.checked, &after);
    if !brought.is_empty() {
        e.refusals = brought;
        return e;
    }
    if matches!(proposal.patch.into, Into::Binding | Into::Workspace) {
        // A binding patch that serves a loop (`served-as`) changes what the
        // workspace's evals run against: the served form answers otherwise
        // than the agent's own loop, so it is gated at the rewrite's
        // obligation (approximate: the full suite, dark), and its verdict is
        // filed under a key whose bound set holds the served form. Any other
        // is the bound workspace's own run.
        fn serves(v: &serde_json::Value) -> bool {
            match v {
                serde_json::Value::Object(m) => m.iter().any(|(k, x)| k == "served-as" || serves(x)),
                serde_json::Value::Array(a) => a.iter().any(serves),
                _ => false,
            }
        }
        if serves(&proposal.patch.body) {
            let (need, dark) = compiled::obligation_gate(compiled::obligation_of(&after.catalogue(), proposal));
            e.gate = need.word().to_string();
            e.dark = dark;
        } else {
            e.gate = "key".to_string();
            e.dark = false;
        }
        return e;
    }
    base.of(&name);
    let base: &BaseSide = base;
    let (Some((brd, _, bir)), Some((ard, alock))) = (base.compiled.get(&name).and_then(Option::as_ref), compiled::compile(&after, &name, false)) else {
        e.refusals.push(
            Refusal::new(
                A_PATCH_THAT_DOES_NOT_CHECK,
                format!("Deployment '{name}' does not compile with proposal '{}' laid over it", proposal.id),
                "a patched deployment that compiles",
                "it does not compile",
                "Propose again against the deployment as it is; a patch that does not compile is never evaluated.",
            )
            .on(name.clone()),
        );
        return e;
    };
    // A patch that makes the deployment research is never put forward as
    // one that may be bound.
    let research = |c: &pact_loader::serving::Checked| {
        c.catalogue().deployment(&name).map(|d| pact_loader::serving::research::reasons(&c.catalogue(), d)).unwrap_or_default()
    };
    let (was, now) = (research(&base.checked), research(&after));
    if was.is_empty() && !now.is_empty() {
        e.refusals.push(
            Refusal::new(
                super::A_PATCH_THAT_MAKES_IT_RESEARCH,
                format!("Proposal '{}' makes deployment '{name}' research: it {}", proposal.id, now.join("; ")),
                "a patched deployment that may still be bound",
                "a research deployment, never bound until its gate lifts",
                "Leave the deployment on what is released; a research package is recommended only once its gate lifts.",
            )
            .on(name.clone()),
        );
        return e;
    }
    // A patch that brings a refusal of the IR's own invariants is refused.
    let brought = new_ir_refusals(&base.checked, brd, &after, &ard, &alock);
    if !brought.is_empty() {
        e.refusals = brought;
        return e;
    }
    let changes = compiled::changes(brd, &ard);
    e.transition = compiled::classes(&changes);
    let (need, dark) = compiled::gate(compiled::obligation_of(&after.catalogue(), proposal), brd, &ard, &changes);
    e.gate = need.word().to_string();
    e.dark = dark;
    e.cost = demand_delta(bir, &ir_of(&after, &ard, &alock));
    e.measure = measure(&after.catalogue(), &name, Some(&ard));
    e
}

/// The refusals of the IR's own invariants that the patched deployment's IR
/// holds and the base's does not (by rule and path, counted): what a patch
/// brings. Both IRs are built from their resolved deployment alone.
pub(super) fn new_ir_refusals(
    base: &pact_loader::serving::Checked,
    brd: &ResolvedDeployment,
    after: &pact_loader::serving::Checked,
    ard: &ResolvedDeployment,
    alock: &pact_loader::serving::lock::Lock,
) -> Vec<Refusal> {
    let before = build(&Inputs::new(base.catalogue(), brd));
    let mut inputs = Inputs::new(after.catalogue(), ard);
    inputs.lock = Some(alock);
    let now = build(&inputs);
    let key = |r: &Refusal| (r.rule, r.path.clone().unwrap_or_default().replace(&brd.deployment, ""));
    let mut was: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    for r in &before.refusals {
        *was.entry(key(r)).or_default() += 1;
    }
    let mut out = Vec::new();
    for r in now.refusals {
        match was.get_mut(&key(&r)) {
            Some(n) if *n > 0 => *n -= 1,
            _ => out.push(r),
        }
    }
    out
}

/// The plan a measurement of the patched deployment would follow.
fn measure(cat: &Catalogue, deployment: &str, rd: Option<&ResolvedDeployment>) -> MeasurePlan {
    let text = |n: Option<&Node>| n.and_then(pact_loader::serving::text_of);
    let harness = text(cat.measurement(deployment).and_then(|m| m.get("provenance")).and_then(|p| p.get("harness")));
    let at_least = rd
        .and_then(|r| r.field("revision.at-least-samples"))
        .and_then(|f| super::fields::number(&f.value))
        .or_else(|| text(cat.deployment(deployment).and_then(|d| d.get("revision")).and_then(|r| r.get("at-least-samples"))).and_then(|t| t.parse().ok()));
    let site = || {
        rd.and_then(|r| r.cluster.profile.as_ref())
            .and_then(|p| cat.records("profiles", &p.name))
            .and_then(|r| text(r.get("min-suite-cases")))
            .and_then(|t| t.parse::<f64>().ok())
    };
    let samples = at_least.or_else(site).map_or(pact_control::gate::table::Table::compiled().minimum_cases, |n| n.max(1.0) as u64);
    MeasurePlan { load: load_envelope(cat, deployment), harness, samples, traffic: "synthetic".to_string() }
}

/// How the IR's demand moves from `before` to `after`, term by term
/// (`compute`, `memory.<tier>`, …): every node's and hyperedge's figure of a
/// term summed on each side. A term a side does not hold is 0 there. The
/// delta is no better than its weakest figure: its provenance is the least
/// sure kind any contributing figure has (measured, calibrated, recorded,
/// predicted, unknown — in that order), and an unknown figure, or figures of
/// one term in two units, make it unknown.
pub(crate) fn demand_delta(before: &Ir, after: &Ir) -> DemandVector {
    type Side = BTreeMap<String, Vec<Figure>>;
    fn collect(ir: &Ir) -> Side {
        let mut out: Side = BTreeMap::new();
        let vectors = ir.nodes.iter().map(|n| &n.demand).chain(ir.hyperedges.iter().map(|h| &h.demand));
        for v in vectors {
            for (term, f) in v.figures() {
                out.entry(term).or_default().push(f.clone());
            }
        }
        out
    }
    let (b, a) = (collect(before), collect(after));
    let mut terms: Vec<&String> = b.keys().chain(a.keys()).collect();
    terms.sort();
    terms.dedup();
    let mut out = DemandVector::default();
    for term in terms {
        let empty = Vec::new();
        let (bs, as_) = (b.get(term).unwrap_or(&empty), a.get(term).unwrap_or(&empty));
        let all: Vec<&Figure> = bs.iter().chain(as_.iter()).collect();
        let unit = all.first().map(|f| f.unit.clone()).unwrap_or_default();
        let weakest = all
            .iter()
            .max_by(|x, y| {
                let rank = |f: &Figure| ProvenanceKind::ALL.iter().position(|k| *k == f.provenance.kind()).unwrap_or(usize::MAX);
                rank(x).cmp(&rank(y)).then_with(|| y.provenance.to_json().to_string().cmp(&x.provenance.to_json().to_string()))
            })
            .map(|f| f.provenance.clone());
        let figure = if all.iter().any(|f| f.unit != unit) {
            Figure::unknown(unit, format!("the figures of `{term}` are in more than one unit"))
        } else if let Some(FigureProvenance::Unknown { why }) = &weakest {
            Figure::unknown(unit, why.clone())
        } else {
            let sum = |v: &[Figure]| v.iter().map(|f| f.value).sum::<Option<f64>>();
            match (sum(bs), sum(as_), weakest) {
                (Some(x), Some(y), Some(p)) => Figure::new(Some(y - x), unit, p),
                _ => Figure::unknown(unit, format!("a figure of `{term}` is not known")),
            }
        };
        put(&mut out, term, figure);
    }
    out
}

fn put(v: &mut DemandVector, term: &str, f: Figure) {
    if let Some(k) = term.strip_prefix("memory.") {
        v.memory.insert(k.to_string(), f);
    } else if let Some(k) = term.strip_prefix("bandwidth.") {
        v.bandwidth.insert(k.to_string(), f);
    } else if let Some(k) = term.strip_prefix("latency.") {
        v.latency.insert(k.to_string(), f);
    } else if term == "compute" {
        v.compute = Some(f);
    } else if term == "money-per-hour" {
        v.money_per_hour = Some(f);
    } else if term == "energy" {
        v.energy = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Level;
    use crate::testing::IrBuilder;

    fn fig(v: f64, p: FigureProvenance) -> Figure {
        Figure::new(Some(v), "per-hour", p)
    }

    /// Mutation, measured: taking the delta's provenance from the surest
    /// figure instead of the weakest fails this test.
    #[test]
    fn a_delta_is_no_surer_than_its_weakest_figure() {
        let op = crate::ir::spec_to_ir().into_iter().find_map(|r| r.op).unwrap();
        let rec = FigureProvenance::Recorded { source: "records/x".into() };
        let pred = FigureProvenance::Predicted { model: "memory-bandwidth-bound@1".into(), fidelity: "bound".into() };
        let before = IrBuilder::new("d").node("a", Level::L3, &op).figure("a", "money-per-hour", fig(10.0, rec.clone())).build();
        let after = IrBuilder::new("d")
            .node("a", Level::L3, &op)
            .figure("a", "money-per-hour", fig(6.0, rec.clone()))
            .node("b", Level::L3, &op)
            .figure("b", "money-per-hour", fig(1.0, pred.clone()))
            .figure("b", "energy", Figure::unknown("kWh", "not measured"))
            .build();
        let d = demand_delta(&before, &after);
        let m = d.money_per_hour.unwrap();
        assert_eq!(m.value, Some(-3.0));
        assert_eq!(m.provenance, pred, "a delta with a predicted figure in it is predicted");
        let e = d.energy.unwrap();
        assert_eq!(e.value, None, "an unknown figure makes the delta unknown");
    }
}
