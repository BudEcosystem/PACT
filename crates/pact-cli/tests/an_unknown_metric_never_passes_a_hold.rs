//! An unknown metric never passes a hold (docs/102 §8.3: `when-unknown:
//! hold`, "unknown never passes"; §8.4 `on-stall`).
//!
//! The ramp of r13's surge is held by r13's `holds-if` — `error-rate` (a share
//! under 1% over 10m) and `first-reply-within` (its p95 under the promised
//! 1s) — with `at-least-samples: 500`. A step advances only when every
//! condition holds AND both its sample floor and its time floor are met.
//!
//! - one value unknown (`null`, or not reported at all) holds, however long
//!   the step has run and however many samples the other has;
//! - past `finish-within` (2h of the plan) the hold stalls, and the plan's
//!   `on-stall: restore-previous` puts r12 back;
//! - with `when-unknown: restore-previous` an unknown value stalls at once;
//! - known and good, but too few samples, or too short a time: held;
//! - known and broken: held, naming the value;
//! - a value measured on another revision, on the whole deployment (no
//!   revision said), or over another window than the condition names is not
//!   the condition's value: unknown (docs/102 §8.2, the gate "is a
//!   measurement on the canary share").
//!
//! Mutation, measured: reading an unknown value as passing (skipping it in
//! `conditions` of `change/holds.rs`) fails `an_unknown_value_holds_however_long_the_step_has_run`;
//! dropping the time floor fails `a_step_waits_for_its_samples_and_its_time`;
//! reading a sample of any revision (or of none) in `sample` fails
//! `a_value_of_another_revision_or_window_is_unknown`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::time::Duration;

use pact_control::change::holds::holds;
use pact_control::change::{Advance, OnStall, OpKind, PlanOp, WhenUnknown};
use pact_control::observed::{InFlight, MetricSample, Observed};
use plan_live::*;

fn ramp() -> (PlanOp, Observed, OnStall) {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let p = plan_of(&mut r13, &observed).plan;
    let op = p.ops.iter().find(|o| o.op == OpKind::ShiftSplit && !o.holds_if.is_empty()).unwrap().clone();
    (op, observed, p.on_stall)
}

fn metric(name: &str, statistic: &str, at: Option<&str>, over: Option<&str>, value: Option<f64>, samples: u64) -> MetricSample {
    MetricSample {
        name: name.to_string(),
        statistic: statistic.to_string(),
        at: at.map(str::to_string),
        over: over.map(str::to_string),
        value,
        samples,
        revision: None,
    }
}

/// The two conditions' samples, measured on the revision the ramp shifts
/// to (`op.revision`, set by [`on`]), error-rate over its 10m window.
fn with(mut o: Observed, error_rate: Option<f64>, p95: Option<f64>, samples: u64) -> Observed {
    o.metrics = vec![
        metric("error-rate", "share", None, Some("10m"), error_rate, samples),
        metric("first-reply-within", "percentile", Some("p95"), None, p95, samples),
    ];
    o
}

/// `o`'s samples said to be measured on `revision`.
fn on(mut o: Observed, revision: &str) -> Observed {
    for m in &mut o.metrics {
        m.revision = Some(revision.to_string());
    }
    o
}

const HOUR: Duration = Duration::from_secs(3600);

#[test]
fn an_unknown_value_holds_however_long_the_step_has_run() {
    let (op, observed, _) = ramp();
    for o in [on(with(observed.clone(), None, Some(0.4), 10_000), &op.revision), {
        let mut o = on(with(observed.clone(), Some(0.001), Some(0.4), 10_000), &op.revision);
        o.metrics.retain(|m| m.name != "error-rate");
        o
    }] {
        match holds(&op, &o, HOUR) {
            Advance::Hold { why } => assert!(why.contains("error-rate unknown"), "{why}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn past_finish_within_a_hold_stalls_and_on_stall_restores() {
    let (op, observed, on_stall) = ramp();
    let mut o = on(with(observed, None, Some(0.4), 10_000), &op.revision);
    o.taken_at = 3 * 3600;
    o.in_flight = Some(InFlight {
        started_at: 0,
        ..InFlight::default()
    });
    match holds(&op, &o, HOUR) {
        Advance::Stall { why } => assert!(why.contains("past finish-within 2h"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(on_stall, OnStall::RestorePrevious);
}

#[test]
fn when_unknown_restore_previous_stalls_at_once() {
    let (mut op, observed, _) = ramp();
    op.when_unknown = Some(WhenUnknown::RestorePrevious);
    let o = on(with(observed, Some(0.001), None, 10_000), &op.revision);
    assert!(matches!(holds(&op, &o, Duration::from_secs(1)), Advance::Stall { why } if why.contains("first-reply-within unknown")));
}

#[test]
fn a_step_waits_for_its_samples_and_its_time() {
    let (op, observed, _) = ramp();
    let good = on(with(observed.clone(), Some(0.001), Some(0.4), 10_000), &op.revision);
    assert_eq!(holds(&op, &good, HOUR), Advance::Advance);
    let few = on(with(observed.clone(), Some(0.001), Some(0.4), 20), &op.revision);
    assert!(matches!(holds(&op, &few, HOUR), Advance::Hold { why } if why.contains("of the 500")));
    assert!(matches!(holds(&op, &good, Duration::from_secs(60)), Advance::Hold { why } if why.contains("read over 10m")));
}

#[test]
fn a_broken_condition_holds_naming_it() {
    let (op, observed, _) = ramp();
    let slow = on(with(observed, Some(0.001), Some(1.4), 10_000), &op.revision);
    match holds(&op, &slow, HOUR) {
        Advance::Hold { why } => assert!(why.contains("first-reply-within percentile 1.4 is not less than 1"), "{why}"),
        other => panic!("{other:?}"),
    }
}

/// At a 1% canary, the deployment-wide error rate is the old revision's: a
/// value measured on it (or on no revision named) never passes the target's
/// hold, and neither does a value over another window than the 10m the
/// condition names.
#[test]
fn a_value_of_another_revision_or_window_is_unknown() {
    let (op, observed, _) = ramp();
    let old = observed.running[0].short.clone();
    assert_ne!(old, op.revision);
    let good = with(observed.clone(), Some(0.001), Some(0.4), 10_000);
    for (label, o) in [("no revision", good.clone()), ("the old revision", on(good.clone(), &old))] {
        match holds(&op, &o, HOUR) {
            Advance::Hold { why } => assert!(why.contains("error-rate unknown") && why.contains("first-reply-within unknown"), "{label}: {why}"),
            other => panic!("{label}: {other:?}"),
        }
    }
    let mut other_window = on(good, &op.revision);
    other_window.metrics[0].over = Some("30s".to_string());
    match holds(&op, &other_window, HOUR) {
        Advance::Hold { why } => assert!(why.contains("error-rate unknown") && !why.contains("first-reply-within unknown"), "{why}"),
        other => panic!("{other:?}"),
    }
}
