//! **A pre-emption notice drains within it** (docs/102 §10 "spot preemption
//! notice": fault lane; drain within the notice; migrate by replay, or
//! abort; an on-demand replacement).
//!
//! A unit given a notice is drained within that notice. Its in-flight work
//! is migrated by replay when its pool has other ready replicas to recompute
//! it, and aborted when it has none. Then it is rebuilt at its own revision,
//! after the drain. A notice that is no length of time is refused.
//!
//! Mutations, measured (in `crates/pact-control/src/change/fault.rs`
//! `preempted`): writing no `drain_within` fails
//! `a_notice_bounds_the_drain_and_replays_onto_the_rest_of_the_pool`;
//! always migrating fails `a_lone_unit_aborts_what_it_was_doing`; dropping the
//! `after` edge fails the first.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::OpKind;
use pact_control::change::fault::{NO_NOTICE, preempted};
use support::*;

fn state(readers: i64) -> (pact_control::observed::Observed, String, String) {
    let c = checked(&overlay("serving-observed", &[]));
    let (rd, lock) = compile(&c, "observed");
    let mut o = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    for u in &mut o.slice.units {
        if u.pool.as_deref() == Some("readers") {
            u.replicas = Some(readers);
            u.ready = Some(readers);
        }
    }
    (o, rd.pool("readers").unwrap().unit.id.clone(), lock.short())
}

#[test]
fn a_notice_bounds_the_drain_and_replays_onto_the_rest_of_the_pool() {
    let (o, unit, short) = state(2);
    let ops = preempted(&unit, "30s", &o).unwrap_or_else(|r| panic!("{r:?}"));
    assert_eq!(ops.iter().map(|o| o.op).collect::<Vec<_>>(), [OpKind::Drain, OpKind::Rebuild]);
    assert_eq!(ops[0].drain_within.as_deref(), Some("30s"));
    assert_eq!(ops[0].in_flight.as_deref(), Some("migrate"));
    assert_eq!(ops[0].checks, ["replay"], "migrated by replay, never by moving state");
    assert_eq!(ops[1].after, ["f1"]);
    assert!(ops.iter().all(|o| o.revision == short), "on-demand, at its own revision");
}

#[test]
fn a_lone_unit_aborts_what_it_was_doing() {
    let (o, unit, _) = state(1);
    let ops = preempted(&unit, "30s", &o).unwrap();
    assert_eq!(ops[0].in_flight.as_deref(), Some("abort"));
    assert_eq!(ops[0].drain_within.as_deref(), Some("30s"));
}

#[test]
fn a_notice_that_is_no_length_is_refused() {
    let (o, unit, _) = state(2);
    assert_eq!(preempted(&unit, "soon", &o).unwrap_err().rule, NO_NOTICE);
}
