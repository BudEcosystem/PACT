//! **The global op DAG** (docs/102 §8.2): numbering and the order rules.
//!
//! Ops are numbered `o1…` in a topological order whose ties break by (the
//! op's phase, its first pool, its first unit, the order it was written), so
//! one plan always prints one way. [`check`] holds a plan to the two order
//! rules of §8.2:
//!
//! | Rule | Refused when |
//! |---|---|
//! | `serving/a-shift-before-its-gate` | a shift to a revision whose gate is dark (its answers may worsen, or its models change) is not after a dark gate op — unless the plan is a rollback, gate-exempt by key or flagged `ungated-rollback` |
//! | `serving/a-verb-before-its-gate` | a verb on the target, when its gate is dark, is not after a dark gate op (a verb changes units that serve: under a dark gate its pool is a unit replacement), or, under a gate that is not dark, not after the gate op |
//! | `serving/a-shift-before-its-verify` | a shift comes before the verify of an object a build before it applied, on any target |
//! | `serving/an-op-after-nothing` | an op waits for an op that is not before it in the plan |

use std::collections::BTreeSet;

use super::{OpKind, Plan, PlanOp};
use crate::Refusal;
use crate::gate::GateNeed;

/// A shift to an answer-worsening revision before its dark gate.
pub const A_SHIFT_BEFORE_ITS_GATE: &str = "serving/a-shift-before-its-gate";
/// A verb before the gate its change needs.
pub const A_VERB_BEFORE_ITS_GATE: &str = "serving/a-verb-before-its-gate";
/// A shift before the verify of an object it routes to.
pub const A_SHIFT_BEFORE_ITS_VERIFY: &str = "serving/a-shift-before-its-verify";
/// An op that waits for an op not before it.
pub const AN_OP_AFTER_NOTHING: &str = "serving/an-op-after-nothing";

/// Number `ops` `o1…` in a topological order of `after` (indices into
/// `ops`), ties by (op kind, first pool, first unit, index); each op's
/// `after` becomes the ids it waits for.
pub fn number(ops: Vec<PlanOp>, after: &[Vec<usize>]) -> Vec<PlanOp> {
    let n = ops.len();
    let mut indegree: Vec<usize> = (0..n).map(|i| after.get(i).map_or(0, Vec::len)).collect();
    let mut placed: Vec<Option<usize>> = vec![None; n];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    let key = |i: usize| {
        let o = &ops[i];
        (o.op, o.pools.first().cloned().unwrap_or_default(), o.units.first().cloned().unwrap_or_default(), i)
    };
    while order.len() < n {
        let next = (0..n).filter(|i| placed[*i].is_none() && indegree[*i] == 0).min_by_key(|i| key(*i));
        let Some(i) = next else {
            // A cycle: place the rest in the order they were written.
            for (i, slot) in placed.iter_mut().enumerate() {
                if slot.is_none() {
                    *slot = Some(order.len());
                    order.push(i);
                }
            }
            break;
        };
        placed[i] = Some(order.len());
        order.push(i);
        for (j, deps) in after.iter().enumerate() {
            if deps.contains(&i) {
                indegree[j] = indegree[j].saturating_sub(1);
            }
        }
    }
    let id = |i: usize| format!("o{}", placed[i].unwrap_or(i) + 1);
    let mut slots: Vec<Option<PlanOp>> = ops.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|&i| {
            let mut op = slots[i].take()?;
            op.id = id(i);
            let mut deps: Vec<usize> = after.get(i).cloned().unwrap_or_default();
            deps.sort_by_key(|d| placed[*d]);
            op.after = deps.into_iter().map(id).collect();
            Some(op)
        })
        .collect()
}

/// The ops `index` waits for, directly or through others, by index.
pub fn ancestors(ops: &[PlanOp], index: usize) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut todo = vec![index];
    while let Some(i) = todo.pop() {
        for a in &ops[i].after {
            if let Some(j) = ops.iter().position(|o| &o.id == a)
                && out.insert(j)
            {
                todo.push(j);
            }
        }
    }
    out
}

/// Whether the plan skips its gate as a rollback may.
fn gate_exempt(plan: &Plan) -> bool {
    plan.flags.iter().any(|f| f == "gate-exempt" || f == "ungated-rollback")
}

/// What is wrong with the order of `plan`'s ops; empty when nothing.
pub fn check(plan: &Plan) -> Vec<Refusal> {
    let ops = &plan.ops;
    let mut out = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        for a in &op.after {
            let before = ops.iter().position(|o| &o.id == a).is_some_and(|j| j < i);
            if !before {
                out.push(
                    Refusal::new(
                        AN_OP_AFTER_NOTHING,
                        format!("Op {} waits for '{a}', which is not an op before it", op.id),
                        "every op to wait only for ops before it".to_string(),
                        String::new(),
                        "This is the planner's own mistake: report it.".to_string(),
                    )
                    .on(op.id.clone()),
                );
            }
        }
    }
    let dark = plan.gate.need != GateNeed::None && plan.gate.dark && !gate_exempt(plan);
    let gated = plan.gate.need != GateNeed::None && !gate_exempt(plan);
    for (i, op) in ops.iter().enumerate().filter(|(_, o)| o.op == OpKind::Verb && o.revision == plan.target.short) {
        let up = ancestors(ops, i);
        let before = |o: &PlanOp| o.op == OpKind::Gate && (o.dark || !dark);
        let wrong = (dark && ops.iter().any(|o| o.op == OpKind::Verb)) || (gated && !up.iter().any(|j| before(&ops[*j])));
        if wrong {
            out.push(
                Refusal::new(
                    A_VERB_BEFORE_ITS_GATE,
                    format!(
                        "Op {} calls the verb on {} before the gate its change needs{}",
                        op.id,
                        op.pools.join(", "),
                        if dark { ", and the gate is dark: a verb changes units that already serve" } else { "" }
                    ),
                    if dark { "the pool replaced: build → verify → gate (dark) → shift".to_string() } else { "gate → verb".to_string() },
                    format!("the gate needs a {} run{}", plan.gate.need.word(), if dark { ", dark" } else { "" }),
                    "Replace the pool's units instead of calling the verb in place, or run the gate first.".to_string(),
                )
                .on(op.id.clone()),
            );
        }
    }
    for (i, op) in ops.iter().enumerate().filter(|(_, o)| o.op == OpKind::ShiftSplit) {
        let up = ancestors(ops, i);
        if dark && op.revision == plan.target.short && op.steps.iter().any(|s| *s > 0.0) {
            let gated = up.iter().any(|j| ops[*j].op == OpKind::Gate && ops[*j].dark);
            if !gated {
                out.push(
                    Refusal::new(
                        A_SHIFT_BEFORE_ITS_GATE,
                        format!(
                            "Op {} sends traffic to {}, whose answers may change, before its dark gate has run",
                            op.id, plan.target.short
                        ),
                        "build → verify → gate (dark) → shift".to_string(),
                        format!("the gate needs a {} run, dark", plan.gate.need.word()),
                        "Run the bound workspaces' suites against the built, unrouted pools before any shift.".to_string(),
                    )
                    .on(op.id.clone()),
                );
            }
        }
        for b in up.iter().filter(|j| matches!(ops[**j].op, OpKind::BuildPool | OpKind::Rebuild)) {
            let verified: BTreeSet<&String> = up
                .iter()
                .filter(|v| ops[**v].op == OpKind::Verify && ancestors(ops, **v).contains(b))
                .flat_map(|v| ops[*v].objects.iter())
                .collect();
            let missing: Vec<&String> = ops[*b].objects.iter().filter(|o| !verified.contains(o)).collect();
            if !missing.is_empty() {
                out.push(
                    Refusal::new(
                        A_SHIFT_BEFORE_ITS_VERIFY,
                        format!(
                            "Op {} shifts traffic before the verify of what op {} applied: {}",
                            op.id,
                            ops[*b].id,
                            missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                        ),
                        "every object a shift routes to verified first, on every target".to_string(),
                        String::new(),
                        "Verify every object of every target before the shift.".to_string(),
                    )
                    .on(op.id.clone()),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::plan::blank;

    /// Mutation, measured: breaking ties by the order written instead of by
    /// op kind numbers the release before the reserve and fails this test.
    #[test]
    fn ops_are_numbered_in_a_topological_order_ties_by_phase() {
        let ops = vec![blank(OpKind::Release, "r"), blank(OpKind::Reserve, "r"), blank(OpKind::Verify, "r")];
        let after = vec![vec![], vec![], vec![1]];
        let n = number(ops, &after);
        let ids: Vec<(&str, OpKind)> = n.iter().map(|o| (o.id.as_str(), o.op)).collect();
        assert_eq!(ids, vec![("o1", OpKind::Reserve), ("o2", OpKind::Verify), ("o3", OpKind::Release)]);
        assert_eq!(n[1].after, vec!["o1".to_string()]);
    }
}
