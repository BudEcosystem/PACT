//! A shift waits for every target it routes to (docs/102 §8.2 "one DAG
//! across targets"; §10 "a render half-applied across targets").
//!
//! r13 is rendered on a workload target (`lws`) and a gateway target
//! (`llm-d`). The plan's build applies the objects of both; its verify covers
//! every one of them, on both targets; and every shift comes after that
//! verify. A plan whose verify left one target's objects out is refused
//! (`serving/a-shift-before-its-verify`). At run time a render half-applied
//! across targets — the writers' units not up at the plan's generation —
//! holds the verify, so no shift happens, and past `finish-within` it stalls
//! (`on-stall`).
//!
//! Mutation, measured: letting `dag::check` skip the verify rule fails
//! `a_verify_that_leaves_a_target_out_is_refused`; a verify that reads only
//! its first pool (`verify` in `change/holds.rs`) fails
//! `a_render_half_applied_holds_and_then_stalls`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::time::Duration;

use pact_control::change::dag::{A_SHIFT_BEFORE_ITS_VERIFY, ancestors, check};
use pact_control::change::holds::holds;
use pact_control::change::{Advance, OpKind};
use pact_control::observed::{InFlight, MetricSample};
use plan_live::*;

#[test]
fn every_shift_is_after_the_verify_of_every_target() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_of(&mut r13, &spare(&r12)).plan;
    let build = p.ops.iter().find(|o| o.op == OpKind::BuildPool).unwrap();
    for target in TARGETS {
        assert!(build.objects.iter().any(|o| o.starts_with(&format!("{target}/"))), "{target} builds: {:?}", build.objects);
    }
    let verify = p.ops.iter().position(|o| o.op == OpKind::Verify).unwrap();
    for object in &build.objects {
        assert!(p.ops[verify].objects.contains(object), "{object} is verified");
    }
    for (i, _) in p.ops.iter().enumerate().filter(|(_, o)| o.op == OpKind::ShiftSplit) {
        assert!(ancestors(&p.ops, i).contains(&verify));
    }
    assert!(check(&p).is_empty());
}

#[test]
fn a_verify_that_leaves_a_target_out_is_refused() {
    let (_root, r12, mut r13) = r12_r13();
    let mut p = plan_of(&mut r13, &spare(&r12)).plan;
    let verify = p.ops.iter().position(|o| o.op == OpKind::Verify).unwrap();
    p.ops[verify].objects.retain(|o| !o.starts_with("lws/"));
    let refused = check(&p);
    assert!(refused.iter().any(|r| r.rule == A_SHIFT_BEFORE_ITS_VERIFY && r.message().contains("lws/")), "{refused:?}");
}

#[test]
fn a_render_half_applied_holds_and_then_stalls() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let planned = plan_of(&mut r13, &observed);
    let verify_at = planned.plan.ops.iter().position(|o| o.op == OpKind::Verify).unwrap();
    let verify = planned.plan.ops[verify_at].clone();
    let mut at = boundary(&planned, &observed, verify_at, None);
    at.metrics = ["routed-request", "hand-off-kv"]
        .iter()
        .map(|n| MetricSample {
            name: (*n).to_string(),
            statistic: "count".to_string(),
            value: Some(3.0),
            samples: 3,
            revision: Some(verify.revision.clone()),
            ..MetricSample::default()
        })
        .collect();
    let g = verify.fence;
    at.slice.gateway_replicas = vec![("gw-0".to_string(), g)];
    assert_eq!(holds(&verify, &at, Duration::from_secs(30)), Advance::Advance, "applied on both targets");
    // The workload target never applied the writers: half-applied.
    for u in &mut at.slice.units {
        if u.pool.as_deref() == Some("writers") {
            u.generation = Some(1);
            u.ready = Some(0);
        }
    }
    match holds(&verify, &at, Duration::from_secs(30)) {
        Advance::Hold { why } => assert!(why.contains("half-applied: pool writers"), "{why}"),
        other => panic!("{other:?}"),
    }
    at.taken_at = 3 * 3600;
    at.in_flight = Some(InFlight {
        started_at: 0,
        ..at.in_flight.clone().unwrap_or_default()
    });
    assert!(matches!(holds(&verify, &at, Duration::from_secs(30)), Advance::Stall { why } if why.contains("half-applied")));
}
