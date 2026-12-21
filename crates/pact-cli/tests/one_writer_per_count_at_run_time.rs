//! **One writer per count, at run time** (docs/102 §8.7 rules 1 and 2, §15
//! test 29): the controller's count lane is the one writer of every pool's
//! count. Where the observed state shows a target's own controller enabled
//! that touches a pool's count (the render-target record says what each
//! controller touches), the count lane writes nothing to that pool: its
//! decision holds the count where it is, says why, and the refusal is
//! `serving/two-writers-at-run-time`. A controller no record describes is
//! taken to touch every count — nothing says it leaves them alone.
//!
//! Mutation (docs/102 test 29: "leave a target's own autoscaler enabled
//! beside C9"), measured: make `laws::count_lane::at_run_time` skip
//! `writer_table::co_writers_on` and
//! `an_enabled_target_autoscaler_stops_the_count_lane` and
//! `a_controller_no_record_describes_stops_it_too` fail (2 of 4).

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;

use pact_control::laws::count_lane::{self, CountOutcome};
use pact_control::observed::{MetricSample, Observed};
use pact_loader::serving::resolved::CoWriterState;
use pact_render::TargetRecord;

const RULE: &str = "serving/two-writers-at-run-time";

fn metric(name: &str, value: f64) -> MetricSample {
    MetricSample {
        name: name.to_string(),
        statistic: "mean".to_string(),
        over: Some("1m".to_string()),
        value: Some(value),
        samples: 600,
        ..MetricSample::default()
    }
}

/// chat-b-pd running at its floors, both signals at three times their
/// lines, with `co_writers` as the target reports them.
fn decide(co_writers: &[(&str, CoWriterState)]) -> (CountOutcome, Observed) {
    let c = support::example();
    let (rd, lock) = support::compile(&c, "chat-b-pd");
    let mut observed = support::running(&rd, &lock, &[("gpu-80g", 32, 48)]);
    observed.metrics = vec![metric("queue-depth", 30.0), metric("running-requests", 30.0)];
    observed.slice.co_writers = co_writers.iter().map(|(n, s)| ((*n).to_string(), *s)).collect();
    let cat = c.catalogue();
    let lines = BTreeMap::from([("queue-depth".to_string(), 10.0), ("running-requests".to_string(), 10.0)]);
    let read = count_lane::read(&cat, &rd, &observed, &BTreeMap::new(), &lines);
    let record = TargetRecord::from_catalogue(&cat, "render-targets", "aibrix").expect("the record");
    let out = count_lane::at_run_time(&read.inputs, &read.extras, &read.joint, &read.order, &observed, &[record]);
    (out, observed)
}

fn value(out: &CountOutcome, pool: &str) -> i64 {
    out.decisions.iter().find(|d| d.pool == pool).map(|d| d.value).expect("a decision")
}

#[test]
fn with_the_target_autoscaler_off_the_count_lane_writes() {
    let (out, _) = decide(&[("pod-autoscaler", CoWriterState::Disabled)]);
    assert!(out.refusals.is_empty(), "{out:?}");
    assert!(value(&out, "writers") > 1, "{out:?}");
    assert!(value(&out, "readers") > 1, "{out:?}");
}

#[test]
fn an_enabled_target_autoscaler_stops_the_count_lane() {
    let (out, observed) = decide(&[("pod-autoscaler", CoWriterState::Enabled)]);
    for pool in ["readers", "writers"] {
        let now: i64 = observed.slice.units.iter().filter(|u| u.pool.as_deref() == Some(pool)).filter_map(|u| u.replicas).sum();
        assert_eq!(value(&out, pool), now, "held where it is: {out:?}");
        let d = out.decisions.iter().find(|d| d.pool == pool).unwrap();
        assert_eq!(d.clamped_by.as_deref(), Some("co-writer"));
        assert!(d.why.contains("pod-autoscaler"), "{d:?}");
    }
    assert_eq!(out.refusals.len(), 2, "{out:?}");
    assert!(out.refusals.iter().all(|r| r.rule == RULE));
    let said = out.refusals[0].message();
    assert!(said.contains("records/render-targets/aibrix.yaml says it touches"), "{said}");
    let json = out.to_json();
    assert_eq!(json["refusals"].as_array().map(Vec::len), Some(2));
}

#[test]
fn a_controller_no_record_describes_stops_it_too() {
    let (out, _) = decide(&[("site-scaler", CoWriterState::Enabled)]);
    assert_eq!(out.refusals.len(), 2, "{out:?}");
    assert!(out.refusals[0].message().contains("no render-target record says what it touches"));
}

#[test]
fn a_controller_that_touches_no_count_is_not_a_second_writer() {
    let (out, _) = decide(&[("strategy-header", CoWriterState::Enabled)]);
    assert!(out.refusals.is_empty(), "{out:?}");
}
