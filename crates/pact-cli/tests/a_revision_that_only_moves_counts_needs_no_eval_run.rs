//! doc 101 §12 test 11: **a revision that changes only counts, placement or
//! transports changes no answer and needs no eval run** (docs/101 §7.1;
//! docs/102 §6.11's last row, `counts-or-placement-only`).
//!
//! r1 of `chat-b-pd` runs, gated: a verdict of its key says the refund
//! desk's suite passed. r2 raises the writers' floor from one unit to two.
//! The gate is `none`: no gate op in the plan, nothing held, no verdict
//! looked for. The same change on a revision nobody gated is that binding's
//! own run (see `a_new_binding_needs_its_own_key`).
//!
//! Mutation measured: "run the suites on every revision" — `Table::need`
//! answering `GateNeed::Full` whenever any fact holds, the
//! `counts-or-placement-only` row included — fails
//! `moving_a_count_needs_no_eval_run` (need full, a gate op, the plan held at
//! it).

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::change::{OpKind, Status};
use pact_control::gate::{GateNeed, VerdictState};

const MORE_WRITERS: (&str, &str, &str) = (TARGET, "writers: {at-least: 1, at-most: 16", "writers: {at-least: 2, at-most: 16");

#[test]
fn moving_a_count_needs_no_eval_run() {
    let mut s = Scene::new(&[FP8], &[FP8, MORE_WRITERS]);
    s.pass_running();
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::None, false), "{:#}", d.to_json());
    assert_eq!(d.verdict, VerdictState::NotNeeded);
    assert!(d.held.is_empty() && d.cannot_vouch.is_empty() && d.refusals.is_empty(), "{:#}", d.to_json());
    assert_eq!(d.reasons.len(), 1, "{:#}", d.to_json());
    assert!(d.reasons[0].starts_with("counts-or-placement-only: "), "{}", d.reasons[0]);
    assert_eq!(d.bound, vec!["refund-desk".to_string()], "the workspace is bound, and still nothing is run");
    let plan = s.plan(&d);
    assert!(plan.ops.iter().all(|o| o.op != OpKind::Gate), "{:#}", plan.to_json());
    assert_eq!(plan.status, Status::Ready, "{:#}", plan.to_json());
}

#[test]
fn nothing_changed_is_no_fact_at_all() {
    let mut s = Scene::new(&[FP8], &[FP8]);
    s.pass_running();
    let d = s.decide();
    assert_eq!(d.need, GateNeed::None);
    assert!(d.reasons.is_empty(), "{:#}", d.to_json());
}
