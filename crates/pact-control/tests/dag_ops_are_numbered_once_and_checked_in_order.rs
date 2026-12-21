//! The op DAG's numbering and order rules (`pact_control::change::dag`,
//! docs/102 §8.2), on ops written by hand.
//!
//! - ids are `o1…` in a topological order, ties broken by (op kind, first
//!   pool, first unit), never by the order the ops were written;
//! - an op that waits for an op not before it is refused
//!   (`serving/an-op-after-nothing`);
//! - a shift after a verify that covers every object the build before it
//!   applied passes; one whose verify misses an object is refused
//!   (`serving/a-shift-before-its-verify`).
//!
//! Mutation, measured: breaking ties by the order written fails
//! `ties_break_by_kind_then_pool_not_by_the_order_written`; dropping the
//! `after`-is-before check fails `an_op_after_nothing_is_refused`.

use pact_control::change::dag::{A_SHIFT_BEFORE_ITS_VERIFY, AN_OP_AFTER_NOTHING, check, number};
use pact_control::change::plan::blank;
use pact_control::change::{OnStall, OpKind, Plan, PlanKind, PlanOp, Priority, RevisionRef, Status};
use pact_control::gate::GateDecision;

fn op(kind: OpKind, pool: &str) -> PlanOp {
    let mut o = blank(kind, "r2");
    if !pool.is_empty() {
        o.pools = vec![pool.to_string()];
    }
    o
}

fn plan(ops: Vec<PlanOp>) -> Plan {
    Plan {
        deployment: "d".into(),
        target: RevisionRef {
            short: "r2".into(),
            ..RevisionRef::default()
        },
        kind: PlanKind::Surge,
        priority: Priority::Rollout,
        classes: Default::default(),
        gate: GateDecision::default(),
        ops,
        keeps_true: Vec::new(),
        k: None,
        on_stall: OnStall::Hold,
        finish_within: None,
        status: Status::Ready,
        flags: Vec::new(),
        refusals: Vec::new(),
    }
}

#[test]
fn ties_break_by_kind_then_pool_not_by_the_order_written() {
    // Two builds after one reserve, written writers first; then one verify after both.
    let ops = vec![op(OpKind::BuildPool, "writers"), op(OpKind::Verify, ""), op(OpKind::Reserve, ""), op(OpKind::BuildPool, "readers")];
    let after = vec![vec![2], vec![0, 3], vec![], vec![2]];
    let n = number(ops, &after);
    let got: Vec<(String, OpKind, Vec<String>)> = n.iter().map(|o| (o.id.clone(), o.op, o.pools.clone())).collect();
    assert_eq!(
        got,
        vec![
            ("o1".to_string(), OpKind::Reserve, vec![]),
            ("o2".to_string(), OpKind::BuildPool, vec!["readers".to_string()]),
            ("o3".to_string(), OpKind::BuildPool, vec!["writers".to_string()]),
            ("o4".to_string(), OpKind::Verify, vec![]),
        ]
    );
    assert_eq!(n[3].after, vec!["o2".to_string(), "o3".to_string()]);
    assert!(check(&plan(n)).is_empty());
}

#[test]
fn an_op_after_nothing_is_refused() {
    let mut a = op(OpKind::Reserve, "");
    a.id = "o1".into();
    let mut b = op(OpKind::Release, "");
    b.id = "o2".into();
    a.after = vec!["o2".into()];
    let refused = check(&plan(vec![a, b]));
    assert!(refused.iter().any(|r| r.rule == AN_OP_AFTER_NOTHING), "{refused:?}");
}

#[test]
fn a_shift_needs_the_verify_of_every_object_built_before_it() {
    let mut build = op(OpKind::BuildPool, "readers");
    build.objects = vec!["a/Kind/x".into(), "b/Kind/y".into()];
    let mut verify = op(OpKind::Verify, "readers");
    verify.objects = build.objects.clone();
    let mut shift = op(OpKind::ShiftSplit, "readers");
    shift.steps = vec![1.0];
    let ok = number(vec![build.clone(), verify.clone(), shift.clone()], &[vec![], vec![0], vec![1]]);
    assert!(check(&plan(ok)).is_empty());
    verify.objects.pop();
    let short = number(vec![build, verify, shift], &[vec![], vec![0], vec![1]]);
    let refused = check(&plan(short));
    assert!(refused.iter().any(|r| r.rule == A_SHIFT_BEFORE_ITS_VERIFY && r.message().contains("b/Kind/y")), "{refused:?}");
}
