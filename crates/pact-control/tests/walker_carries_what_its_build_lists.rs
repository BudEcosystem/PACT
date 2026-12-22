//! What a walker build carries (docs/102 §6.8): a plan's closed-kernel
//! members held to a build record's `kernel-members:`, built here by hand so
//! each kernel is tried alone.
//!
//! Mutation, measured: `uses` leaving out the hop graph's fan-out fails
//! `a_work_that_hands_on_to_two_is_a_fork`; `held` treating a kernel the
//! record does not list as carried fails `a_kernel_the_record_leaves_out_is_carried_by_none`;
//! `carriable` refusing with no record fails `no_record_holds_nothing`.

use std::collections::BTreeMap;

use pact_control::walker::{self, DispatchPlan, FieldSet, Hop, Member, ValueSource, WalkPlan};
use serde_json::json;

fn hop(id: &str, from: &str, to: &str, dispatch: DispatchPlan) -> Hop {
    Hop {
        id: id.into(),
        from_work: from.into(),
        to_work: to.into(),
        from_pool: "p".into(),
        to_pool: "q".into(),
        carries: None,
        cadence: "request".into(),
        pairs_within: "revision".into(),
        dispatch,
        returns: None,
        bills: None,
        fork: None,
        join: None,
    }
}

fn plan(hops: Vec<Hop>) -> WalkPlan {
    WalkPlan {
        deployment: "d".into(),
        revision: "r".into(),
        api: Some("chat".into()),
        starts_at: None,
        hops,
        choosers: Vec::new(),
        picker_fallback: None,
        billing: BTreeMap::new(),
        refusals: Vec::new(),
        mirrors: Vec::new(),
        ..WalkPlan::default()
    }
}

fn rendezvous() -> DispatchPlan {
    DispatchPlan::Protocol {
        connector: "c".into(),
        member: Member::ConcurrentRendezvous,
        producer: vec![FieldSet {
            pointer: "/r".into(),
            source: ValueSource::Minted("u63".into()),
        }],
        consumer: Vec::new(),
        copy: None,
        member_facts: Vec::new(),
        on_producer_failure: "fail-consumer".into(),
        failure_call: None,
    }
}

#[test]
fn a_protocol_hop_uses_its_member_sources_and_failure_policy() {
    let p = plan(vec![hop("a", "x", "y", rendezvous())]);
    let used = walker::carry::uses(&p);
    let words = |k: &str| used.get(k).map(|s| s.iter().cloned().collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(words("dispatch"), vec!["concurrent-rendezvous"]);
    assert_eq!(words("value-sources"), vec!["minted"]);
    assert_eq!(words("minted"), vec!["u63"]);
    assert_eq!(words("producer-failure"), vec!["fail-consumer"]);
    assert_eq!(words("route"), vec!["sequence"]);
    assert_eq!(words("apis"), vec!["chat"]);
}

#[test]
fn a_work_that_hands_on_to_two_is_a_fork() {
    let p = plan(vec![hop("a", "x", "y", DispatchPlan::Local), hop("b", "x", "z", DispatchPlan::Local), hop("c", "y", "w", DispatchPlan::Local), hop("d", "z", "w", DispatchPlan::Local)]);
    let route: Vec<String> = walker::carry::uses(&p)["route"].iter().cloned().collect();
    assert_eq!(route, vec!["fork", "join", "sequence"]);
    let looped = plan(vec![hop("a", "x", "y", DispatchPlan::Local), hop("b", "y", "x", DispatchPlan::Local)]);
    assert!(walker::carry::uses(&looped)["route"].contains("loop"));
}

#[test]
fn a_build_that_lists_every_member_carries_the_plan() {
    let p = plan(vec![hop("a", "x", "y", rendezvous())]);
    let record = json!({"kernel-members": {
        "route": ["sequence"], "dispatch": ["concurrent-rendezvous"], "value-sources": ["minted"],
        "minted": ["u63"], "producer-failure": ["fail-consumer"], "apis": ["chat"]}});
    assert!(walker::carry::carriable(&p, Some(&record)).is_empty());
}

#[test]
fn a_kernel_the_record_leaves_out_is_carried_by_none() {
    let p = plan(vec![hop("a", "x", "y", rendezvous())]);
    let record = json!({"kernel-members": {
        "route": ["sequence"], "dispatch": ["sequential-forward"], "value-sources": ["minted"],
        "producer-failure": ["fail-consumer"], "apis": ["chat"]}});
    let r = walker::carry::carriable(&p, Some(&record));
    let said: Vec<(&str, &str)> = r.iter().map(|r| (r.rule, r.path.as_deref().unwrap_or_default())).collect();
    assert_eq!(said, vec![(walker::carry::CANNOT_CARRY, "kernel-members.dispatch"), (walker::carry::CANNOT_CARRY, "kernel-members.minted")]);
}

#[test]
fn no_record_holds_nothing() {
    let p = plan(vec![hop("a", "x", "y", rendezvous())]);
    assert!(walker::carry::carriable(&p, None).is_empty());
}
