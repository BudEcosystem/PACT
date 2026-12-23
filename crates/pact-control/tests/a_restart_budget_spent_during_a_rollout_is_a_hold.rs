//! **A restart budget spent during a rollout is a hold hit** (docs/102
//! §6.7 "a unit that restarts more often than this is replaced", §8.3
//! `holds-if`, §8.4 `on-stall`; §17.12 "recorded as not built").
//!
//! r13 of `serving-live` with its writers' budget written,
//! `restarts: {at-most: 3, within: 10m}`, planned from the spare site
//! (a surge) and stopped once its build is done. The verify, the gate and
//! the shifts judge r13: when a writers unit of r13 is observed restarted
//! more than three times, each of them **stalls**, naming the unit, and the
//! plan's `on-stall` (`restore-previous`) applies. Restarts within the
//! budget say nothing; a readers unit (no budget written) is held to none;
//! a writers unit whose restarts are not known **holds** the op — never a
//! stall on what is not known, never a pass either. Units of r12 restarting
//! do not stall r13's ops.
//!
//! Mutation, measured (each by hand on `change/holds.rs`, then restored):
//! - no restart budget read in `holds` (`restart_budget` returning `None`):
//!   fails `a_unit_past_its_budget_stalls_the_ops_that_judge_its_revision`
//!   and `unknown_restarts_hold_and_never_stall`;
//! - `>=` for `>` (the budget's last restart a stall): fails
//!   `restarts_within_the_budget_say_nothing`;
//! - unknown restarts read as none (a pass): fails
//!   `unknown_restarts_hold_and_never_stall`;
//! - every unit observed, whatever its revision: fails
//!   `restarts_within_the_budget_say_nothing` (r12's unit stalls r13's verify).

mod plan_live;
mod support;

use std::time::Duration;

use pact_control::change::holds::holds;
use pact_control::change::{Advance, OnStall, OpKind, PlanOp};
use pact_control::observed::Observed;
use plan_live::*;

struct Scene {
    ops: Vec<PlanOp>,
    at: Observed,
    r13: String,
    r12: String,
}

fn scene() -> Scene {
    let (root, r12, _r13) = r12_r13();
    let writers = "  writers:\n    engine: token-engine-b\n";
    let text = r13_text().replacen(writers, "  writers:\n    engine: token-engine-b\n    restarts: {at-most: 3, within: 10m}\n", 1);
    let mut r13 = compile_as(&root, &text);
    let observed = spare(&r12);
    let planned = plan_of(&mut r13, &observed);
    let p = &planned.plan;
    assert_eq!(p.on_stall, OnStall::RestorePrevious);
    let kinds: Vec<OpKind> = p.ops.iter().map(|o| o.op).collect();
    assert_eq!(kinds[..3], [OpKind::Reserve, OpKind::BuildPool, OpKind::Verify], "{:#}", p.to_json());
    // Stopped once the build is done: r13's units run and its compile output
    // is stored.
    let at = boundary(&planned, &observed, 2, None);
    assert!(at.running.iter().any(|r| r.short == r13.short()));
    Scene {
        ops: p.ops.clone(),
        at,
        r13: r13.short(),
        r12: r12.short(),
    }
}

fn restarted(mut o: Observed, revision: &str, pool: &str, n: Option<i64>) -> Observed {
    for u in o.slice.units.iter_mut().filter(|u| u.revision.as_deref() == Some(revision) && u.pool.as_deref() == Some(pool)) {
        u.restarts = n;
    }
    o
}

fn judging(s: &Scene) -> Vec<&PlanOp> {
    s.ops.iter().filter(|o| matches!(o.op, OpKind::Verify | OpKind::ShiftSplit | OpKind::Gate)).collect()
}

#[test]
fn a_unit_past_its_budget_stalls_the_ops_that_judge_its_revision() {
    let s = scene();
    let o = restarted(s.at.clone(), &s.r13, "writers", Some(5));
    for op in judging(&s) {
        match holds(op, &o, Duration::from_secs(3600)) {
            Advance::Stall { why } => {
                assert!(why.contains("#pool/writers/unit") && why.contains(&s.r13), "names the unit: {why}");
                assert!(why.contains("restarted 5 time(s), past its budget of 3 within 10m"), "{why}");
            }
            other => panic!("{} {}: {other:?}", op.id, op.op.word()),
        }
    }
}

#[test]
fn restarts_within_the_budget_say_nothing() {
    let s = scene();
    let verify = s.ops.iter().find(|o| o.op == OpKind::Verify).unwrap();
    let within = restarted(s.at.clone(), &s.r13, "writers", Some(3));
    let readers = restarted(within.clone(), &s.r13, "readers", Some(99));
    // r12's units, even reported in a pool r13 budgets, are not r13's.
    let mut old = restarted(readers.clone(), &s.r12, "together", Some(99));
    for u in old.slice.units.iter_mut().filter(|u| u.revision.as_deref() == Some(s.r12.as_str())) {
        u.pool = Some("writers".into());
    }
    for o in [within, readers, old] {
        match holds(verify, &o, Duration::from_secs(3600)) {
            Advance::Stall { why } => panic!("{why}"),
            Advance::Hold { why } => assert!(!why.contains("restart"), "{why}"),
            Advance::Advance => {}
        }
    }
}

#[test]
fn unknown_restarts_hold_and_never_stall() {
    let s = scene();
    let o = restarted(s.at.clone(), &s.r13, "writers", None);
    for op in judging(&s) {
        match holds(op, &o, Duration::ZERO) {
            Advance::Hold { why } => assert!(why.contains("restarts of unit") && why.contains("unknown"), "{why}"),
            other => panic!("{} {}: {other:?}", op.id, op.op.word()),
        }
    }
}
