//! **An interleaved reserve holds the devices it drains** (docs/102 §8.4:
//! capacity is "a C6 `reserve()` with a fencing token, held from the first
//! step; never a read, so no other deployment takes the devices in
//! between"; §17.12 "recorded as not built").
//!
//! r12 → r13 on a full `site-full` (eight r12 units, nothing free) plans
//! interleaved with `k = 5`: drain five r12 units, rebuild one reader and
//! two writers from the ten devices they free, verify, shift, retire the
//! rest. The plan's first op, its `reserve`, names under `holds-devices`
//! every instance a rebuild of the plan takes over; from the moment the
//! rebuild frees their devices they are the plan's (the simulator's `held`,
//! per class): the rebuild takes them first, the four it does not need stay
//! held — not free — until the plan's `release`, and another pool's build
//! (a `reserve` of units to build beside) cannot take them in between.
//!
//! A surge drains nothing: its reserve holds nothing and its JSON is as
//! before (no `holds-devices` key). A plan stopped after its drain and
//! planned again holds the drained instances it takes over.
//!
//! Mutation, measured (each run by hand on `crates/pact-control/src/change/`,
//! then restored):
//! - the reserve naming nothing (no `hold_devices` in `plan.rs::interleave`):
//!   fails `the_reserve_names_every_instance_its_rebuilds_take_over`,
//!   `another_pools_build_cannot_take_the_held_devices` and
//!   `a_plan_stopped_after_its_drain_holds_what_it_drained`;
//! - freed devices of a held instance going to `free` (no `held` routing in
//!   `simulate.rs::remove`): fails
//!   `another_pools_build_cannot_take_the_held_devices` (the foreign build
//!   takes two of the four left over);
//! - `release` not giving held devices back: fails the last assertion of
//!   `another_pools_build_cannot_take_the_held_devices` (ten free at the end);
//! - `PlanOp::to_json` printing `holds-devices` when empty: fails
//!   `a_surge_holds_nothing_and_prints_as_before`.

mod plan_live;
mod support;

use pact_control::change::OpKind;
use pact_control::change::plan::blank;
use pact_control::change::simulate::{State, apply, check, instance_id, run};
use plan_live::*;

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn the_reserve_names_every_instance_its_rebuilds_take_over() {
    let (_root, r12, mut r13) = r12_r13();
    let planned = plan_of(&mut r13, &full(&r12));
    let p = &planned.plan;
    assert_eq!(p.k, Some(5), "{:#}", p.to_json());
    let reserve = &p.ops[0];
    assert_eq!(reserve.op, OpKind::Reserve);
    let drain = &p.ops[1];
    assert_eq!(drain.op, OpKind::Drain);
    assert_eq!(drain.units.len(), 5);
    assert_eq!(reserve.holds_devices(), sorted(drain.units.clone()), "held from the first step");
    let rebuild = &p.ops[2];
    assert_eq!(rebuild.op, OpKind::Rebuild);
    assert_eq!(sorted(rebuild.disturbs.clone()), reserve.holds_devices(), "released to the rebuild that takes them over");

    let json = p.to_json();
    let printed: Vec<String> = json["ops"][0]["holds-devices"].as_array().expect("printed").iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(printed, reserve.holds_devices());
    let checks = json["ops"][0]["checks"].as_array().unwrap();
    assert!(checks.iter().all(|c| !c.as_str().unwrap().starts_with("holds-devices")), "printed once, under its own key: {checks:?}");
}

#[test]
fn a_surge_holds_nothing_and_prints_as_before() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_of(&mut r13, &spare(&r12)).plan;
    assert_eq!(p.ops[0].op, OpKind::Reserve);
    assert!(p.ops[0].holds_devices().is_empty());
    for op in p.to_json()["ops"].as_array().unwrap() {
        assert!(op.get("holds-devices").is_none(), "{op:#}");
    }
}

#[test]
fn another_pools_build_cannot_take_the_held_devices() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = full(&r12);
    let planned = plan_of(&mut r13, &observed);
    let (ops, ctx) = (&planned.plan.ops, &planned.ctx);
    let start = State::read(&observed, ctx);
    assert_eq!(start.free["gpu-80g"], 0);

    // Up to and including the rebuild: ten devices freed, six rebuilt on,
    // four left the plan's, none free.
    let at = run(&ops[..3], &start, ctx);
    assert!(at.broken.is_empty(), "{:?}", at.broken);
    assert_eq!(at.state.held.get("gpu-80g").copied(), Some(4), "{:?}", at.state.held);
    assert_eq!(at.state.free["gpu-80g"], 0);

    // Another pool's build in between: a reserve of one two-device unit to
    // build beside. The held devices are not free to it.
    let mut stolen = at.state.clone();
    let mut other = blank(OpKind::Reserve, "elsewhere");
    let writers = ctx.target_units.get("writers").expect("a writers unit").clone();
    other.units = vec![instance_id(&writers, "elsewhere", 1)];
    apply(&other, &mut stolen, ctx, None);
    assert_eq!(check(&stolen, ctx), vec!["devices-within(gpu-80g)".to_string()], "a drained device is never another build's");

    // The plan itself runs to the end, keeping every invariant, and its
    // release gives back what it still holds.
    let end = run(ops, &start, ctx);
    assert!(end.broken.is_empty(), "{:?}", end.broken);
    assert!(end.state.held.is_empty(), "{:?}", end.state.held);
    assert_eq!(end.state.free["gpu-80g"], 10, "sixteen less the six the new pools take");
}

#[test]
fn a_plan_stopped_after_its_drain_holds_what_it_drained() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = full(&r12);
    let planned = plan_of(&mut r13, &observed);
    let drained = sorted(planned.plan.ops[1].units.clone());
    // Stopped once its reserve and drain are done.
    let at = boundary(&planned, &observed, 2, None);
    let again = plan_of(&mut r13, &at).plan;
    let reserve = again.ops.first().unwrap_or_else(|| panic!("{:#}", again.to_json()));
    assert_eq!(reserve.op, OpKind::Reserve, "{:#}", again.to_json());
    let held = reserve.holds_devices();
    for id in &drained {
        assert!(held.contains(id), "{id} held: {held:?}\n{:#}", again.to_json());
    }
}
