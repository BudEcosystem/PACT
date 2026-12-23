//! **A fault replacement keeps revision and fingerprint** (docs/102 §8.7
//! rule 10, §10; acceptance 102-20).
//!
//! A rollout to N+1 is under way: the writers already run N+1, the readers
//! still run N, and N+1 changes the cache block size (so the readers' kept
//! state's fingerprint). A readers' unit crashes. The fault lane puts it
//! back as it ran: at N, on its device class, platform and build, with N's
//! state fingerprint — never at head (N+1), whose state the other readers
//! could not hand off to. Asked for on another device class, it is refused:
//! that is a revision. A unit hung but alive is first made unroutable.
//!
//! Mutation (docs/102 test 20: "replace a failed unit at head"), measured:
//! in `crates/pact-control/src/change/fault.rs`, `fingerprint` reading the
//! in-flight revision (head) before the unit's own fails
//! `a_crashed_unit_is_rebuilt_at_its_own_revision_and_fingerprint` (and the
//! hung and not-stored tests); `replace_on` not comparing the class fails
//! `another_device_class_is_a_revision`; `hung` dropping the rebuild's
//! `after` edge fails `a_hung_unit_is_made_unroutable_then_replaced`.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::fault::{ACROSS, WITHOUT_REVISION, hung, replace, replace_on};
use pact_control::change::{Class, OpKind};
use pact_control::observed::{InFlight, Observed};
use support::*;

const FILE: &str = "deployments/observed/deployment.yaml";

/// The readers' kv fingerprint printed in `rd`.
fn readers_state(rd: &pact_loader::serving::resolved::ResolvedDeployment) -> String {
    let v = rd.to_json();
    v["works"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == "read-prompt")
        .and_then(|w| w["ports"].as_array().unwrap().iter().find_map(|p| p["fingerprint"].as_str().map(str::to_string)))
        .unwrap()
}

struct Case {
    observed: Observed,
    unit: String,
    n: String,
    head: String,
    n_state: String,
    head_state: String,
}

fn case() -> Case {
    let c = checked(&overlay("serving-observed", &[]));
    let (rd, lock) = compile(&c, "observed");
    let h = checked(&overlay(
        "serving-observed",
        &[
            (FILE, "settings: {cache.block-size: \"16\"", "settings: {cache.block-size: \"32\""),
            (FILE, "settings: {cache.block-size: \"16\"", "settings: {cache.block-size: \"32\""),
        ],
    ));
    let (head, head_lock) = compile(&h, "observed");
    let mut o = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    o.running.push(stored(&head, &head_lock));
    for u in &mut o.slice.units {
        if u.pool.as_deref() == Some("writers") {
            u.revision = Some(head_lock.short());
        }
    }
    o.in_flight = Some(InFlight {
        revision: head_lock.short(),
        plan_digest: "sha256:p".into(),
        done: vec!["o1".into(), "o2".into()],
        current: Some("o3".into()),
        step: None,
        started_at: 0,
        priority: "rollout".into(),
        builds: None,
    });
    let unit = rd.pool("readers").unwrap().unit.id.clone();
    Case {
        observed: o,
        unit,
        n: lock.short(),
        head: head_lock.short(),
        n_state: readers_state(&rd),
        head_state: readers_state(&head),
    }
}

#[test]
fn a_crashed_unit_is_rebuilt_at_its_own_revision_and_fingerprint() {
    let c = case();
    assert_ne!(c.n_state, c.head_state, "the fixture moves the readers' state");
    let op = replace(&c.unit, &c.observed).unwrap_or_else(|r| panic!("{r:?}"));
    assert_eq!(op.op, OpKind::Rebuild);
    assert_eq!(op.class, Some(Class::U));
    assert_eq!(op.revision, c.n, "never at head ({})", c.head);
    assert_eq!(op.units, std::slice::from_ref(&c.unit));
    assert!(op.checks.contains(&format!("revision={}", c.n)), "{:?}", op.checks);
    assert!(op.checks.contains(&"device-class=gpu-80g".to_string()), "{:?}", op.checks);
    assert!(op.checks.contains(&"platform=device-runtime@12.4".to_string()), "{:?}", op.checks);
    assert!(op.checks.contains(&"build=2.1".to_string()), "{:?}", op.checks);
    assert!(op.checks.contains(&format!("state={}", c.n_state)), "{:?}", op.checks);
    assert!(!op.checks.contains(&format!("state={}", c.head_state)), "{:?}", op.checks);
}

#[test]
fn another_device_class_is_a_revision() {
    let c = case();
    let r = replace_on(&c.unit, "gpu-40g", &c.observed).unwrap_err();
    assert_eq!(r.rule, ACROSS);
    assert!(replace_on(&c.unit, "gpu-80g", &c.observed).is_ok());
}

#[test]
fn a_unit_whose_revision_is_not_stored_is_not_guessed() {
    let mut c = case();
    c.observed.running.retain(|s| s.short != c.n);
    let r = replace(&c.unit, &c.observed).unwrap_err();
    assert_eq!(r.rule, WITHOUT_REVISION);
}

#[test]
fn a_hung_unit_is_made_unroutable_then_replaced() {
    let c = case();
    let ops = hung(&c.unit, &c.observed).unwrap_or_else(|r| panic!("{r:?}"));
    assert_eq!(ops.iter().map(|o| o.op).collect::<Vec<_>>(), [OpKind::Drain, OpKind::Rebuild]);
    assert_eq!(ops[0].checks, ["unroutable"]);
    assert_eq!(ops[0].in_flight.as_deref(), Some("abort"));
    assert_eq!(ops[1].after, ["f1"]);
    assert!(ops.iter().all(|o| o.revision == c.n));
}
