//! **Infeasible bounds after a fault keep the critical-path floor**
//! (docs/102 §8.7 rule 11, §10 "bounds infeasible after a fault").
//!
//! After a fault the deployment has fewer devices than its floors and its
//! ratio together need. The count lane lets the bounds give way in
//! `replicas.when-bounds-conflict` order (`[floors, ratio, ceiling]`, the
//! first kept longest), keeps the pool the route's `answers-from` runs on —
//! `writers`, the critical path — at its floor throughout, gives back
//! devices from the pool that `yields-first`, and says what gave way in an
//! event. The devices there are are never exceeded; when not even the
//! critical-path floor fits them, it gets what fits and everything else gives
//! way.
//!
//! The fixture is `tests/trees/serving-laws` with its ratio tightened to
//! "at least one reader per writer", so two devices short already break it.
//!
//! Mutation, measured: let the critical pool's floor give way with the
//! others (drop `|| p.extra.critical` in `count_lane::together`) and three
//! of five fail (`a_fault_that_breaks_the_floors_keeps_the_answer_pool_at_its_floor`,
//! `the_written_order_decides_what_is_tried_first`,
//! `when_not_even_the_critical_floor_fits_it_takes_what_fits`); try the
//! bounds in the reverse of the written order and two fail
//! (`a_fault_lets_the_ratio_go_before_the_floors`,
//! `the_written_order_decides_what_is_tried_first`).

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;

use pact_control::laws::count_lane::{self, CountOutcome};
use pact_control::observed::MetricSample;

const PD: &str = "deployments/chat-laws/deployment.yaml";
const RATIO: &str = "{of: readers, to: writers, at-least: 0.25, at-most: 4}";
const ONE_TO_ONE: &str = "{of: readers, to: writers, at-least: 1, at-most: 4}";

/// chat-laws running four of each, every signal at its line, left with
/// `devices` after the fault.
fn decide(devices: u64, edits: &[(&str, &str, &str)]) -> CountOutcome {
    let root = support::overlay("serving-laws", edits);
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, lock) = support::compile(&c, "chat-laws");
    let mut observed = support::running(&rd, &lock, &[("gpu-80g", 0, 64)]);
    for u in &mut observed.slice.units {
        (u.replicas, u.ready) = (Some(4), Some(4));
    }
    observed.metrics = ["queue-depth", "running-requests"]
        .iter()
        .map(|n| MetricSample {
            name: (*n).to_string(),
            statistic: "mean".to_string(),
            value: Some(10.0),
            samples: 600,
            ..MetricSample::default()
        })
        .collect();
    let lines = BTreeMap::from([("queue-depth".to_string(), 10.0), ("running-requests".to_string(), 10.0)]);
    let mut read = count_lane::read(&c.catalogue(), &rd, &observed, &BTreeMap::new(), &lines);
    assert!(read.extras["writers"].critical && !read.extras["readers"].critical, "answers-from runs on writers");
    read.joint.devices_available = Some(devices);
    count_lane::decide(&read.inputs, &read.extras, &read.joint, &read.order)
}

fn value(out: &CountOutcome, pool: &str) -> i64 {
    out.decisions.iter().find(|d| d.pool == pool).map(|d| d.value).expect("a decision")
}

fn gave_way(out: &CountOutcome) -> String {
    out.events
        .iter()
        .find(|e| e.what == "bounds-gave-way")
        .map(|e| e.says.clone())
        .unwrap_or_else(|| panic!("an event says what gave way: {out:#?}"))
}

#[test]
fn a_fault_lets_the_ratio_go_before_the_floors() {
    // Floors with the ratio need 2 readers + 2 writers = 8 devices; 7 are left.
    let out = decide(7, &[(PD, RATIO, ONE_TO_ONE)]);
    assert_eq!(value(&out, "writers"), 2, "the critical path at its floor: {out:#?}");
    assert_eq!(value(&out, "readers"), 1, "{out:#?}");
    let says = gave_way(&out);
    assert!(says.contains("gave way: ratio"), "{says}");
    assert!(says.contains("kept floors"), "{says}");
    assert!(says.contains("'writers'"), "{says}");
}

#[test]
fn a_fault_that_breaks_the_floors_keeps_the_answer_pool_at_its_floor() {
    // Floors alone need 1 reader + 2 writers = 6 devices; 4 are left.
    let out = decide(4, &[(PD, RATIO, ONE_TO_ONE)]);
    assert_eq!(value(&out, "writers"), 2, "{out:#?}");
    assert_eq!(value(&out, "readers"), 0, "{out:#?}");
    let readers = out.decisions.iter().find(|d| d.pool == "readers").unwrap();
    assert_eq!(readers.clamped_by.as_deref(), Some("when-bounds-conflict"), "{readers:?}");
    let says = gave_way(&out);
    assert!(says.contains("floors") && says.contains("ratio"), "{says}");
}

#[test]
fn the_written_order_decides_what_is_tried_first() {
    // `ratio` named first is tried first. With the critical-path floor it
    // needs readers ≥ writers ≥ 2, eight devices of seven, so it cannot be
    // kept even with every other floor let go; it goes, and the floors —
    // tried next — still hold, so they are kept.
    let order = "when-bounds-conflict: [floors, ratio, ceiling]";
    let out = decide(7, &[(PD, RATIO, ONE_TO_ONE), (PD, order, "when-bounds-conflict: [ratio, floors, ceiling]")]);
    assert_eq!((value(&out, "readers"), value(&out, "writers")), (1, 2), "{out:#?}");
    let says = gave_way(&out);
    assert!(says.contains("kept floors, ceiling, gave way: ratio"), "{says}");
    // Readers at least two and at most half the writers: the floors alone
    // take eight devices, the ratio alone (with the critical-path floor) six,
    // both together twelve; eight are left. Named first, the ratio is kept
    // and readers' floor goes; by default the floors are kept and the ratio
    // goes.
    let tight = [
        (PD, RATIO, "{of: readers, to: writers, at-least: 0.25, at-most: 0.5}"),
        (PD, "      at-least: 1\n      at-most: 8", "      at-least: 2\n      at-most: 8"),
    ];
    let mut ratio_first = tight.to_vec();
    ratio_first.push((PD, order, "when-bounds-conflict: [ratio, floors, ceiling]"));
    let out = decide(8, &ratio_first);
    let (r, w) = (value(&out, "readers"), value(&out, "writers"));
    assert!(r < 2 && w >= 2 && 4 * r >= w && 2 * r <= w, "the ratio holds, readers' floor gave way: {out:#?}");
    assert!(gave_way(&out).contains("gave way: floors"), "{out:#?}");
    let out = decide(8, &tight);
    assert_eq!((value(&out, "readers"), value(&out, "writers")), (2, 2), "the default keeps the floors: {out:#?}");
    assert!(gave_way(&out).contains("gave way: ratio"), "{out:#?}");
}

#[test]
fn when_not_even_the_critical_floor_fits_it_takes_what_fits() {
    let out = decide(2, &[]);
    assert_eq!(value(&out, "writers"), 1, "two devices hold one member of two: {out:#?}");
    assert_eq!(value(&out, "readers"), 0);
    assert!(gave_way(&out).contains("not even the critical-path floor fits"), "{out:#?}");
}

#[test]
fn with_room_nothing_gives_way() {
    let out = decide(64, &[(PD, RATIO, ONE_TO_ONE)]);
    assert!(out.events.iter().all(|e| e.what != "bounds-gave-way"), "{out:#?}");
    assert_eq!((value(&out, "readers"), value(&out, "writers")), (4, 4));
}
