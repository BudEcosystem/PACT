//! `holds` for the ops that are not a shift, a verify or a retire (those have
//! acceptance tests of their own in `pact-cli`): on ops and observed states
//! written by hand.
//!
//! - a reserve advances once the fence observed is at its generation;
//! - a gate advances only on a passed verdict;
//! - a drain advances once its units are observed drained, or its
//!   `drain-within` has passed;
//! - a build, a rebuild, a verb, a rotate and a release advance (applying is
//!   the act; the verify after them is what is waited for);
//! - any op still held past `finish-within` stalls.
//!
//! - a drain of five instances advances only once five replicas of that
//!   unit and revision are drained, not one;
//! - a verify waits for as many ready instances of each pool as its build
//!   left (`replicas`), and for a routed request seen on the revision it
//!   verifies, not on another.
//!
//! Mutation, measured: a reserve that advances on any fence fails
//! `a_reserve_waits_for_its_fence`; a drain that never looks at
//! `drain-within` fails `a_drain_waits_for_its_units_or_its_time`; a drain
//! satisfied by any drained row of the unit fails
//! `a_drain_counts_the_replicas_drained`; a verify satisfied by any ready
//! unit of the pool fails `a_verify_waits_for_every_instance_its_build_made`;
//! a routed request of any revision passing fails
//! `a_routed_request_counts_only_on_the_revision_verified`.

use std::time::Duration;

use pact_control::change::holds::holds;
use pact_control::change::plan::blank;
use pact_control::change::simulate::instance_id;
use pact_control::change::{Advance, OpKind};
use pact_control::observed::{Fence, MetricSample, Observed};
use pact_loader::serving::resolved::ObservedUnit;

#[test]
fn a_reserve_waits_for_its_fence() {
    let mut op = blank(OpKind::Reserve, "r2");
    op.fence = Some(5);
    let mut o = Observed {
        generation_seen: Some(4),
        ..Observed::default()
    };
    assert!(matches!(holds(&op, &o, Duration::ZERO), Advance::Hold { why } if why.contains("not yet 5")));
    o.fence = Some(Fence {
        generation: 5,
        ..Fence::default()
    });
    assert_eq!(holds(&op, &o, Duration::ZERO), Advance::Advance);
}

#[test]
fn a_gate_advances_only_on_a_passed_verdict() {
    let mut op = blank(OpKind::Gate, "r2");
    op.checks = vec!["verdict(missing)".into()];
    assert!(matches!(holds(&op, &Observed::default(), Duration::ZERO), Advance::Hold { why } if why.contains("missing")));
    op.checks = vec!["verdict(passed)".into()];
    assert_eq!(holds(&op, &Observed::default(), Duration::ZERO), Advance::Advance);
}

#[test]
fn a_drain_waits_for_its_units_or_its_time() {
    let mut op = blank(OpKind::Drain, "r1");
    op.units = vec![instance_id("u", "r1", 1)];
    op.drain_within = Some("60s".into());
    let mut o = Observed::default();
    o.slice.units = vec![ObservedUnit {
        unit: "u".into(),
        revision: Some("r1".into()),
        replicas: Some(1),
        ready: Some(1),
        ..ObservedUnit::default()
    }];
    assert!(matches!(holds(&op, &o, Duration::from_secs(10)), Advance::Hold { .. }));
    assert_eq!(holds(&op, &o, Duration::from_secs(61)), Advance::Advance, "past drain-within");
    o.slice.units[0].drained = true;
    assert_eq!(holds(&op, &o, Duration::from_secs(10)), Advance::Advance, "drained");
}

#[test]
fn applying_ops_advance_and_held_ops_stall_past_finish_within() {
    for kind in [OpKind::BuildPool, OpKind::Rebuild, OpKind::Verb, OpKind::Rotate, OpKind::Release] {
        assert_eq!(holds(&blank(kind, "r2"), &Observed::default(), Duration::ZERO), Advance::Advance, "{kind:?}");
    }
    let mut gate = blank(OpKind::Gate, "r2");
    gate.checks = vec!["verdict(missing)".into(), "finish-within(1h)".into()];
    assert!(matches!(holds(&gate, &Observed::default(), Duration::from_secs(3601)), Advance::Stall { why } if why.contains("past finish-within 1h")));
}

#[test]
fn a_drain_counts_the_replicas_drained() {
    let mut op = blank(OpKind::Drain, "r1");
    op.units = (4..=8).map(|n| instance_id("u", "r1", n)).collect();
    op.drain_within = Some("60s".into());
    let mut o = Observed::default();
    let row = |replicas: i64, drained: bool| ObservedUnit {
        unit: "u".into(),
        revision: Some("r1".into()),
        replicas: Some(replicas),
        ready: Some(replicas),
        drained,
        ..ObservedUnit::default()
    };
    o.slice.units = vec![row(7, false), row(1, true)];
    match holds(&op, &o, Duration::from_secs(1)) {
        Advance::Hold { why } => assert!(why.contains("5 unit(s) not yet drained"), "{why}"),
        other => panic!("one of five drained: {other:?}"),
    }
    o.slice.units = vec![row(3, false), row(5, true)];
    assert_eq!(holds(&op, &o, Duration::from_secs(1)), Advance::Advance);
}

fn routed(revision: Option<&str>) -> MetricSample {
    MetricSample {
        name: "routed-request".into(),
        statistic: "count".into(),
        value: Some(1.0),
        samples: 1,
        revision: revision.map(str::to_string),
        ..MetricSample::default()
    }
}

fn writers(replicas: i64, ready: i64) -> ObservedUnit {
    ObservedUnit {
        unit: "u-w".into(),
        pool: Some("writers".into()),
        revision: Some("r2".into()),
        generation: Some(2),
        replicas: Some(replicas),
        ready: Some(ready),
        ..ObservedUnit::default()
    }
}

#[test]
fn a_verify_waits_for_every_instance_its_build_made() {
    let mut op = blank(OpKind::Verify, "r2");
    op.pools = vec!["writers".into()];
    op.fence = Some(2);
    op.checks = vec!["units-ready".into(), "routed-request".into()];
    op.replicas.insert("writers".into(), 2);
    let mut o = Observed {
        metrics: vec![routed(Some("r2"))],
        ..Observed::default()
    };
    o.slice.units = vec![writers(2, 1)];
    match holds(&op, &o, Duration::from_secs(1)) {
        Advance::Hold { why } => assert!(why.contains("pool writers has 1 ready of the 2"), "{why}"),
        other => panic!("one of two ready: {other:?}"),
    }
    o.slice.units = vec![writers(2, 2)];
    assert_eq!(holds(&op, &o, Duration::from_secs(1)), Advance::Advance);
}

#[test]
fn a_routed_request_counts_only_on_the_revision_verified() {
    let mut op = blank(OpKind::Verify, "r2");
    op.pools = vec!["writers".into()];
    op.fence = Some(2);
    op.checks = vec!["routed-request".into()];
    let mut o = Observed::default();
    o.slice.units = vec![writers(1, 1)];
    for (label, m) in [("the old revision", routed(Some("r1"))), ("no revision", routed(None))] {
        o.metrics = vec![m];
        assert!(matches!(holds(&op, &o, Duration::from_secs(1)), Advance::Hold { why } if why.contains("routed-request unknown")), "{label}");
    }
    o.metrics = vec![routed(Some("r2"))];
    assert_eq!(holds(&op, &o, Duration::from_secs(1)), Advance::Advance);
}
