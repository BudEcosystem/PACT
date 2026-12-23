//! The live-change fixture (`tests/trees/serving-live`), shared by the
//! planner's tests here and the acceptance tests of `pact-cli` (which reach
//! it, and `support`, by `#[path]`).
//!
//! `chat-live` is written as r12 (aggregated@1, from the tree's README),
//! compiled and stored as the running revision of an observed state; then
//! r13 (pd-split@2, the tree's own deployment) is written back and compiled
//! as the target. [`r14`] is r13 with a start-bound setting of its writers
//! changed, and [`rollback`] is r12 again with `revision.restores`.
//!
//! The diff and the gate are read through the foundation's signatures
//! (`pact_control::change::diff`, `pact_control::gate::decide`), so the
//! planner is tested end to end over S6's diff and S9's gate.
#![allow(dead_code)]

use std::collections::BTreeSet;

use camino::Utf8PathBuf;
use pact_control::change::Diff;
use pact_control::gate::{GateDecision, GateInput};
use pact_control::observed::Observed;
use pact_loader::serving::Checked;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::RenderSet;

use crate::support::*;

/// The fixture's deployment file, catalogue-relative.
pub const FILE: &str = "deployments/chat-live/deployment.yaml";

/// r12, as the tree's README writes it.
pub fn r12_text() -> String {
    let readme = std::fs::read_to_string(repo().join("tests/trees/serving-live/README.md")).unwrap();
    let start = readme.find("```yaml\n").expect("the README holds r12") + "```yaml\n".len();
    let end = start + readme[start..].find("```").expect("r12 ends");
    readme[start..end].to_string()
}

/// r13, the tree's own deployment.
pub fn r13_text() -> String {
    std::fs::read_to_string(repo().join("tests/trees/serving-live").join(FILE)).unwrap()
}

/// r14: r13 with its writers' graph capture changed (a start-bound setting:
/// the writers are replaced, the readers kept).
pub fn r14_text() -> String {
    let r13 = r13_text();
    let writers = "  writers:\n    engine: token-engine-b\n";
    assert!(r13.contains(writers), "r13 has writers");
    r13.replacen(writers, "  writers:\n    engine: token-engine-b\n    settings: {compile.graphs: piecewise}\n", 1)
}

/// r12 again, restoring `restored` (`<label>@<lock digest>`).
pub fn rollback_text(restored: &str) -> String {
    format!("{}revision:\n  restores: \"{restored}\"\n", r12_text())
}

/// One compiled revision of chat-live.
pub struct Rev {
    pub checked: Checked,
    pub rd: ResolvedDeployment,
    pub lock: Lock,
}

impl Rev {
    pub fn short(&self) -> String {
        self.lock.short()
    }
}

/// A copy of the worked catalogue with the fixture laid over it.
pub fn root() -> Utf8PathBuf {
    overlay("serving-live", &[])
}

/// chat-live written as `text` in `root`, checked clean and compiled.
pub fn compile_as(root: &Utf8PathBuf, text: &str) -> Rev {
    std::fs::write(root.join(FILE), text).unwrap();
    let checked = checked(root);
    // The fixture's own files check clean; the rest of the worked catalogue
    // is other tests' business.
    let mine: Vec<String> = checked
        .diags
        .items()
        .iter()
        .filter(|d| d.severity == pact_diag::Severity::Error)
        .filter(|d| ["deployments/chat-live/", "clusters/site-full/"].iter().any(|f| d.span.file.as_str().contains(f)))
        .map(|d| format!("{}: {}", d.rule, d.message))
        .collect();
    assert!(mine.is_empty(), "{mine:#?}");
    let (rd, lock) = compile(&checked, "chat-live");
    Rev { checked, rd, lock }
}

/// r12 and r13, in one catalogue.
pub fn r12_r13() -> (Utf8PathBuf, Rev, Rev) {
    let root = root();
    let r12 = compile_as(&root, &r12_text());
    let r13 = compile_as(&root, &r13_text());
    (root, r12, r13)
}

/// r12 running at its floors (four units), with `free` of sixteen devices free.
pub fn r12_running(r12: &Rev, free: u64) -> Observed {
    running(&r12.rd, &r12.lock, &[("gpu-80g", free, 16)])
}

/// Full: r12's count lane has grown it to eight units; nothing is free.
pub fn full(r12: &Rev) -> Observed {
    let mut o = r12_running(r12, 0);
    for u in &mut o.slice.units {
        u.replicas = Some(8);
        u.ready = Some(8);
    }
    o
}

/// Spare: r12 at its floor of four units, eight devices free.
pub fn spare(r12: &Rev) -> Observed {
    r12_running(r12, 8)
}

/// None: r12 at its floor of four units, nothing free.
pub fn none(r12: &Rev) -> Observed {
    r12_running(r12, 0)
}

/// The diff behind the foundation's signature (S6's body).
pub fn diff_of(rd: &ResolvedDeployment, lock: &Lock, observed: &Observed) -> Diff {
    pact_control::change::diff(rd, lock, observed)
}

/// The gate behind the foundation's signature (S9's body).
pub fn gate_of(rev: &Rev, diff: &Diff, observed: &Observed) -> GateDecision {
    let cat = rev.checked.catalogue();
    pact_control::gate::decide(&GateInput {
        cat: &cat,
        target: &rev.rd,
        lock: &rev.lock,
        diff,
        observed,
        restores: None,
    })
}

/// The target rendered on `targets` at the generation above the observed one.
pub fn render_at(rev: &mut Rev, observed: &Observed, targets: &[&str]) -> RenderSet {
    rev.rd.revision.generation = Some(pact_control::change::plan::generation_of(observed));
    render(&rev.rd, &rev.lock, &rev.checked, targets)
}

/// The two targets the acceptance tests render on: a workload target and a
/// gateway target.
pub const TARGETS: [&str; 2] = ["lws", "llm-d"];

/// A plan, with the context it was checked in and what it was made from.
pub struct Planned {
    pub plan: pact_control::change::Plan,
    pub ctx: pact_control::change::simulate::Context,
    pub diff: Diff,
    pub gate: GateDecision,
}

/// The plan of `rev` from `observed`, rendered on [`TARGETS`]; the gate is
/// `gate` when given, else none: these tests are of capacity, order and
/// holds, and the gate's own tests write the decision they plan under (the
/// binary's end-to-end test reads S9's through `gate::decide`).
pub fn plan_with_gate(rev: &mut Rev, observed: &Observed, gate: Option<GateDecision>) -> Planned {
    let renders = render_at(rev, observed, &TARGETS);
    let diff = diff_of(&rev.rd, &rev.lock, observed);
    let gate = gate.unwrap_or_default();
    let input = pact_control::change::PlanInput {
        target: &rev.rd,
        lock: &rev.lock,
        renders: &renders,
        observed,
        diff: &diff,
        gate: &gate,
    };
    let opts = pact_control::change::plan::Options::default();
    let plan = pact_control::change::plan::plan_with(&input, &opts);
    let ctx = pact_control::change::plan::context(&input, &opts);
    Planned { plan, ctx, diff, gate }
}

/// The plan of `rev` from `observed`.
pub fn plan_of(rev: &mut Rev, observed: &Observed) -> Planned {
    plan_with_gate(rev, observed, None)
}

/// What is observed once `plan`'s first `done` ops have been applied (and,
/// when `step` is given, op `done` — a shift — up to that step), with the plan
/// written as in flight.
pub fn boundary(planned: &Planned, observed: &Observed, done: usize, step: Option<usize>) -> Observed {
    use pact_control::change::simulate::{State, apply};
    let ops = &planned.plan.ops;
    let mut state = State::read(observed, &planned.ctx);
    for op in &ops[..done] {
        apply(op, &mut state, &planned.ctx, None);
    }
    if let (Some(s), Some(op)) = (step, ops.get(done)) {
        apply(op, &mut state, &planned.ctx, Some(s));
    }
    let mut o = state.write(observed, &planned.ctx);
    o.in_flight = Some(pact_control::observed::InFlight {
        revision: planned.plan.target.short.clone(),
        done: ops[..done].iter().map(|op| op.id.clone()).collect(),
        current: ops.get(done).map(|op| op.id.clone()),
        step: step.map(|s| s as u64),
        started_at: observed.taken_at,
        priority: planned.plan.priority.word().to_string(),
        builds: Some(
            ops.iter()
                .filter(|op| matches!(op.op, pact_control::change::OpKind::BuildPool | pact_control::change::OpKind::Rebuild))
                .map(|op| op.id.clone())
                .collect(),
        ),
        ..Default::default()
    });
    o
}

/// Run every op of `planned` from `observed`; the state it ends in, or the
/// first invariant it broke.
pub fn run_all(planned: &Planned, observed: &Observed) -> Result<pact_control::change::simulate::State, String> {
    use pact_control::change::simulate::{State, run};
    let start = State::read(observed, &planned.ctx);
    let r = run(&planned.plan.ops, &start, &planned.ctx);
    match r.broken.first() {
        Some((op, broken)) => Err(format!("after {op}: {}", broken.join(", "))),
        None => Ok(r.state),
    }
}

/// Whether `state` has converged on `label`: every unit runs it, and it is
/// sent all the traffic.
pub fn converged_on(state: &pact_control::change::simulate::State, label: &str) -> Result<(), String> {
    let other: BTreeSet<&str> = state.instances.iter().map(|i| i.revision.as_str()).filter(|r| *r != label).collect();
    if !other.is_empty() {
        return Err(format!("units still run {other:?}"));
    }
    let share = state.shares.get(label).copied().unwrap_or(0.0);
    if (share - 1.0).abs() > 1e-9 || state.shares.len() != 1 {
        return Err(format!("the split is {:?}", state.shares));
    }
    Ok(())
}
