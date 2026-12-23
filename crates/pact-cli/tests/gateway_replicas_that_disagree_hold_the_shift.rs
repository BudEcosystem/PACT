//! Gateway replicas that disagree hold the shift (docs/102 §8.2 "`verify`
//! means … every gateway replica reports the new config generation"; §10).
//!
//! r13 renders on a gateway target, so its verify checks `gateway-acks`: every
//! gateway replica must acknowledge the plan's generation (the observed
//! generation + 1). One replica still at the old generation — or one whose
//! generation is not known, or none reporting at all — holds the verify, and
//! with it every shift after it.
//!
//! Mutation, measured: reading only the first replica's acknowledgement
//! (`verify` in `change/holds.rs`) fails
//! `one_replica_behind_holds_the_verify`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::time::Duration;

use pact_control::change::holds::holds;
use pact_control::change::{Advance, OpKind, PlanOp};
use pact_control::observed::{MetricSample, Observed};
use plan_live::*;

fn verify_and_state() -> (PlanOp, Observed) {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let planned = plan_of(&mut r13, &observed);
    let at = planned.plan.ops.iter().position(|o| o.op == OpKind::Verify).unwrap();
    let verify = planned.plan.ops[at].clone();
    assert!(verify.checks.iter().any(|c| c == "gateway-acks"), "{:?}", verify.checks);
    let mut o = boundary(&planned, &observed, at, None);
    o.metrics = ["routed-request", "hand-off-kv"]
        .iter()
        .map(|n| MetricSample {
            name: (*n).to_string(),
            statistic: "count".to_string(),
            value: Some(1.0),
            samples: 1,
            revision: Some(verify.revision.clone()),
            ..MetricSample::default()
        })
        .collect();
    (verify, o)
}

#[test]
fn every_replica_at_the_generation_lets_it_advance() {
    let (verify, mut o) = verify_and_state();
    let g = verify.fence.unwrap();
    o.slice.gateway_replicas = vec![("gw-0".to_string(), Some(g)), ("gw-1".to_string(), Some(g))];
    assert_eq!(holds(&verify, &o, Duration::from_secs(5)), Advance::Advance);
}

#[test]
fn one_replica_behind_holds_the_verify() {
    let (verify, mut o) = verify_and_state();
    let g = verify.fence.unwrap();
    o.slice.gateway_replicas = vec![("gw-0".to_string(), Some(g)), ("gw-1".to_string(), Some(g - 1))];
    match holds(&verify, &o, Duration::from_secs(5)) {
        Advance::Hold { why } => assert!(why.contains(&format!("gateway replicas disagree: gw-1 at {}", g - 1)), "{why}"),
        other => panic!("{other:?}"),
    }
    o.slice.gateway_replicas = vec![("gw-0".to_string(), Some(g)), ("gw-1".to_string(), None)];
    assert!(matches!(holds(&verify, &o, Duration::from_secs(5)), Advance::Hold { why } if why.contains("gw-1 at unknown")));
    o.slice.gateway_replicas.clear();
    assert!(matches!(holds(&verify, &o, Duration::from_secs(5)), Advance::Hold { .. }));
}
