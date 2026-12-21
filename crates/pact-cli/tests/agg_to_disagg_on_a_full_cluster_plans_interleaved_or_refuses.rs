//! docs/102 §15 test 16: aggregated → disaggregated on a full cluster plans
//! interleaved, or refuses naming the invariant and the capacity fact.
//!
//! `tests/trees/serving-live`: r12 (`aggregated@1`, one pool of two-device
//! units, floor four) runs on `site-full`, sixteen devices; r13
//! (`pd-split@2`, readers floor one, writers floor two) is the target.
//!
//! - **full** — r12 grown to eight units, nothing free: no surge fits (the
//!   new pools need six devices), so the plan is interleaved with `k = 5`,
//!   the largest that keeps `capacity-at-least(3)`; run op by op from the
//!   observed state it keeps every invariant and ends with every unit at r13
//!   and all traffic on it.
//! - **spare** — eight free: a surge, which converges the same way.
//! - **none** — r12 at its floor of four, nothing free: refused, naming
//!   `capacity-at-least(3)`, the six devices wanted and `gpu-80g 0 of 16`.
//!
//! Mutation, measured: assuming surge capacity (`fits` always true in
//! `change/plan.rs`) plans a surge on the full site, which breaks
//! `devices-within(gpu-80g)` — refused, failing
//! `a_full_cluster_plans_interleaved_and_converges`; and refuses the empty
//! site with `devices-within` rather than `capacity-at-least(3)`, failing
//! `no_room_at_all_refuses_naming_the_invariant_and_the_free_devices`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::plan::NO_PLAN;
use pact_control::change::{OpKind, PlanKind, Status};
use plan_live::*;

#[test]
fn a_full_cluster_plans_interleaved_and_converges() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = full(&r12);
    let p = plan_of(&mut r13, &observed);
    assert_eq!(p.plan.status, Status::Ready, "{:#}", p.plan.to_json());
    assert_eq!(p.plan.kind, PlanKind::Interleaved);
    assert_eq!(p.plan.k, Some(5));
    assert!(p.plan.classes.contains(&pact_control::change::Class::T), "a change of `runs` is topology");
    for want in ["at-least-one(role:together)", "at-least-one(role:readers)", "at-least-one(role:writers)", "capacity-at-least(3)", "route-consistent-with-runs"] {
        assert!(p.plan.keeps_true.iter().any(|k| k == want), "keeps {want}: {:?}", p.plan.keeps_true);
    }
    let drains: Vec<_> = p.plan.ops.iter().filter(|o| o.op == OpKind::Drain).collect();
    assert!(!drains.is_empty() && drains.iter().all(|d| d.units.len() <= 5));
    let end = run_all(&p, &observed).unwrap_or_else(|e| panic!("{e}\n{:#}", p.plan.to_json()));
    converged_on(&end, &r13.short()).unwrap();
    assert_eq!(end.free["gpu-80g"], 10, "sixteen less the three new units' six");
}

#[test]
fn spare_devices_surge_and_converge() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let p = plan_of(&mut r13, &observed);
    assert_eq!(p.plan.kind, PlanKind::Surge, "{:#}", p.plan.to_json());
    assert_eq!(p.plan.k, None);
    let end = run_all(&p, &observed).unwrap();
    converged_on(&end, &r13.short()).unwrap();
}

#[test]
fn no_room_at_all_refuses_naming_the_invariant_and_the_free_devices() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_of(&mut r13, &none(&r12));
    assert_eq!(p.plan.status, Status::Refused);
    assert_eq!(p.plan.kind, PlanKind::Refuse);
    let r = p.plan.refusals.iter().find(|r| r.rule == NO_PLAN).unwrap_or_else(|| panic!("{:#}", p.plan.to_json()));
    let said = r.message();
    assert!(said.contains("capacity-at-least(3)"), "{said}");
    assert!(said.contains("6 more gpu-80g device(s)"), "{said}");
    assert!(said.contains("gpu-80g 0 of 16"), "{said}");
}
