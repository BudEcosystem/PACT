//! **`capacity-at-least` reads observed load** (docs/102 §8.3 "capacity at
//! least the promises at `planned-for`"; §17.12 "recorded as not built":
//! it was the smaller floor sum).
//!
//! Per pool, the larger of its floor and ⌈observed sessions ÷ the sessions
//! one member keeps on its device class⌉; per revision the sum; the
//! invariant the smaller of the previous revision's and the target's
//! (`change::capacity`). The observed sessions are the observed state's
//! `sessions` metric; the sessions a member keeps are the deployment's
//! measurement's `per-class` (`measurements/chat-live.yaml`, written into
//! this test's copy of the catalogue).
//!
//! On the full site (r12 grown to eight units, nothing free):
//!
//! - load unknown → the floors: `capacity-at-least(3)`, `k = 5` (the doc's
//!   worked example, unchanged), flagged `capacity-from-floors`;
//! - thirty sessions, ten a member on `gpu-80g` → r12 needs its floor of
//!   four, r13 three readers and three writers: `capacity-at-least(4)`, `k`
//!   falls to 3, and the target is built to three of each pool (not to its
//!   floors of one and two); no flag;
//! - the sessions known and no `per-class` for the class (or the measurement
//!   missing) → the floors, flagged;
//! - a `sessions` sample whose value is not known → the floors, flagged.
//!
//! Mutation, measured (each by hand on `change/capacity.rs` and
//! `change/plan.rs`, then restored): the floors alone whatever is observed
//! (the old `capacity_floor`) fails `observed_sessions_size_the_invariant`
//! and `the_floor_still_holds_under_light_load`; the per-pool `max` dropped
//! (the load alone, the floors ignored) fails both too; no flag when the load is
//! unknown fails `unknown_load_keeps_the_floors_and_says_so`; the target's
//! floors not raised in `plan::context` fails
//! `observed_sessions_size_the_invariant` (built to one and two).

mod plan_live;
mod support;

use std::collections::BTreeMap;

use pact_control::change::capacity::{FROM_FLOORS, per_class};
use pact_control::change::plan::{Options, context, plan_with};
use pact_control::change::{Plan, PlanInput, PlanKind, Status};
use pact_control::observed::{MetricSample, Observed};
use plan_live::*;

const MEASUREMENT: &str = "# What chat-live was measured to keep. Illustrative.\n\
provenance:\n  source: a load run against chat-live (illustrative)\n  harness: a replay of recorded sessions (illustrative)\n  sample-size: 200\n  date: \"2026-12-15\"\n\
driven-at-concurrency: 10\n\
per-class:\n  gpu-80g: 10\n";

fn with_sessions(mut o: Observed, n: Option<f64>) -> Observed {
    o.metrics.push(MetricSample {
        name: "sessions".into(),
        statistic: "count".into(),
        value: n,
        samples: 1,
        ..MetricSample::default()
    });
    o
}

fn planned(rev: &mut Rev, observed: &Observed, per: Option<BTreeMap<String, f64>>) -> (Plan, Option<u64>) {
    let renders = render_at(rev, observed, &TARGETS);
    let diff = diff_of(&rev.rd, &rev.lock, observed);
    let gate = pact_control::gate::GateDecision::default();
    let input = PlanInput {
        target: &rev.rd,
        lock: &rev.lock,
        renders: &renders,
        observed,
        diff: &diff,
        gate: &gate,
    };
    let opts = Options {
        per_class: per,
        ..Options::default()
    };
    let ctx = context(&input, &opts);
    (plan_with(&input, &opts), ctx.capacity_at_least)
}

fn measured() -> (Rev, Rev, Option<BTreeMap<String, f64>>) {
    let (root, r12, _) = r12_r13();
    std::fs::create_dir_all(root.join("measurements")).unwrap();
    std::fs::write(root.join("measurements/chat-live.yaml"), MEASUREMENT).unwrap();
    let r13 = compile_as(&root, &r13_text());
    let per = per_class(&r13.checked.catalogue(), "chat-live");
    (r12, r13, per)
}

#[test]
fn the_measurement_says_what_a_member_keeps() {
    let (_, _, per) = measured();
    assert_eq!(per, Some(BTreeMap::from([("gpu-80g".to_string(), 10.0)])));
}

#[test]
fn unknown_load_keeps_the_floors_and_says_so() {
    let (r12, mut r13, per) = measured();
    let (p, n) = planned(&mut r13, &full(&r12), per.clone());
    assert_eq!((n, p.k, p.kind), (Some(3), Some(5), PlanKind::Interleaved), "{:#}", p.to_json());
    assert!(p.flags.iter().any(|f| f == FROM_FLOORS), "{:?}", p.flags);

    let (p, n) = planned(&mut r13, &with_sessions(full(&r12), None), per);
    assert_eq!((n, p.k), (Some(3), Some(5)));
    assert!(p.flags.iter().any(|f| f == FROM_FLOORS), "a value not known is not known");

    let (p, n) = planned(&mut r13, &with_sessions(full(&r12), Some(50.0)), None);
    assert_eq!((n, p.k), (Some(3), Some(5)));
    assert!(p.flags.iter().any(|f| f == FROM_FLOORS), "no measurement");

    let other = Some(BTreeMap::from([("another-class".to_string(), 10.0)]));
    let (p, _) = planned(&mut r13, &with_sessions(full(&r12), Some(50.0)), other);
    assert!(p.flags.iter().any(|f| f == FROM_FLOORS), "no figure for the pools' class");
}

#[test]
fn observed_sessions_size_the_invariant() {
    let (r12, mut r13, per) = measured();
    let (p, n) = planned(&mut r13, &with_sessions(full(&r12), Some(30.0)), per);
    assert_eq!(n, Some(4), "r12 four units (its floor; three hold the load), r13 six: the smaller");
    assert_eq!(p.status, Status::Ready, "{:#}", p.to_json());
    assert!(p.keeps_true.iter().any(|k| k == "capacity-at-least(4)"), "{:?}", p.keeps_true);
    assert_eq!(p.k, Some(3), "draining a fourth would leave three r12 units serving: {:#}", p.to_json());
    let built = p.ops.iter().rev().find(|o| o.op == pact_control::change::OpKind::Rebuild).expect("rebuilt");
    assert_eq!(
        built.replicas,
        BTreeMap::from([("readers".to_string(), 3), ("writers".to_string(), 3)]),
        "built to what thirty sessions need of each pool, not to its floor"
    );
    assert!(!p.flags.iter().any(|f| f == FROM_FLOORS), "{:?}", p.flags);
}

#[test]
fn the_floor_still_holds_under_light_load() {
    let (r12, mut r13, per) = measured();
    let (p, n) = planned(&mut r13, &with_sessions(full(&r12), Some(5.0)), per);
    assert_eq!(n, Some(3), "one session a pool: every floor stands, r13's three the smaller");
    assert!(!p.flags.iter().any(|f| f == FROM_FLOORS));
}
