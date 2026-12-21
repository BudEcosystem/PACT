//! The walker's planning function (docs/102 §6.6, §6.8), over the resolved
//! deployment: one hop per walked step and pair of pools, dispatched locally,
//! by the stage contract or by a protocol entry; each scorer answered by the
//! gateway, by an operator pool (the remote-scorer path), or by the walker.
//!
//! Fixtures: `tests/trees/serving-walker` (laid over a copy of
//! `examples/serving`), with a served scorer and its operator pool laid over
//! `staged` by the tests that need it (the phase-1 route rules do not yet
//! know a work reached only at choice time: request S2-R3), and
//! `tests/trees/serving-routes`.
//!
//! Mutation, measured: `plan_with` reading every scorer as the walker's
//! fails `a_served_scorer_is_answered_by_its_operator_pool`; accepting any
//! `by-pool` fails `a_by_pool_that_runs_no_work_of_the_kind_is_refused`;
//! dispatching every two-pool hop by its protocol, ignoring the stage
//! contract, fails `both_ends_on_the_stage_contract_forward_one_token`;
//! one hop per step whatever its pools fails
//! `a_work_on_two_pools_is_one_hop_per_pair`.

mod support;

use pact_control::walker::{self, DispatchPlan, FieldSet, ValueSource};
use support::*;

const STAGED: &str = "deployments/staged/deployment.yaml";

/// `staged`, with a scorer answered by an operator pool of the deployment.
fn served(by_pool: &str) -> Vec<(&'static str, &'static str, String)> {
    vec![
        (STAGED, "  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}\n", "  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}\n  score-members: {kind: score, counted-in: items, hands-on-every: request}\n".to_string()),
        (
            STAGED,
            "route:\n",
            "  scorers:\n    engine: contract-engine\n    can-run: [score-members]\n    runs: [score-members]\n    models: [chat-model-b]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on: {devices: [{class: gpu-80g}]}\nroute:\n  also-starts-at: [score-members]\n".to_string(),
        ),
        (STAGED, "    - {scorer: named-score, at: writers}\n", format!("    - {{scorer: named-score, at: writers}}\n    - {{scorer: served-score, at: writers{by_pool}}}\n")),
    ]
}

fn plan_of(tree: &str, changes: &[(&str, &str, String)], deployment: &str) -> walker::WalkPlan {
    let changes: Vec<(&str, &str, &str)> = changes.iter().map(|(f, a, b)| (*f, *a, b.as_str())).collect();
    let root = overlay(tree, &changes);
    let c = checked(&root);
    let (rd, _) = compile(&c, deployment);
    walker::plan::plan_with(&rd, &walker::plan::scorers(&c.catalogue(), &rd))
}

#[test]
fn a_served_scorer_is_answered_by_its_operator_pool() {
    let p = plan_of("serving-walker", &served(", by-pool: scorers"), "staged");
    let by: Vec<(&str, &str)> = p.choosers.iter().map(|c| (c.scorer.as_str(), c.how.as_str())).collect();
    assert_eq!(by, vec![("named-score", "gateway"), ("served-score", "remote")]);
    let served = &p.choosers[1];
    assert_eq!(served.by_pool.as_deref(), Some("scorers"));
    assert_eq!(served.within.as_deref(), Some("20ms"));
    assert!(p.refusals.is_empty(), "{:?}", p.refusals);
}

#[test]
fn a_by_pool_that_runs_no_work_of_the_kind_is_refused() {
    let p = plan_of("serving-walker", &served(", by-pool: writers"), "staged");
    assert_eq!(p.refusals.len(), 1, "{:?}", p.refusals);
    assert_eq!(p.refusals[0].rule, walker::plan::NO_POOL_ANSWERS);
    assert!(p.refusals[0].available.contains("'scorers'"), "{}", p.refusals[0].available);
    let p = plan_of("serving-walker", &served(""), "staged");
    assert_eq!(p.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), vec![walker::plan::NO_POOL_ANSWERS]);
}

#[test]
fn without_the_records_every_scorer_is_the_walkers() {
    let root = overlay("serving-walker", &[]);
    let c = checked(&root);
    let (rd, _) = compile(&c, "staged");
    let p = walker::plan::plan(&rd);
    assert!(p.choosers.iter().all(|c| c.how == "walker"));
}

#[test]
fn both_ends_on_the_stage_contract_forward_one_token() {
    let p = plan_of("serving-walker", &[], "staged");
    assert_eq!(p.hops.len(), 1);
    let h = &p.hops[0];
    let DispatchPlan::StageContract { request, token_from } = &h.dispatch else {
        panic!("the stage contract: {:?}", h.dispatch)
    };
    assert_eq!(token_from, "/pact/stage/token");
    assert!(request.contains(&FieldSet {
        pointer: "/pact/stage/revision".into(),
        source: ValueSource::Literal(serde_json::json!(p.revision))
    }));
    assert!(request.contains(&FieldSet {
        pointer: "/pact/stage/hop".into(),
        source: ValueSource::Literal(serde_json::json!(h.id))
    }));
}

#[test]
fn a_protocol_hop_carries_the_entry_as_moves() {
    let p = plan_of("serving-walker", &[], "paired");
    let DispatchPlan::Protocol { member, producer, consumer, copy, on_producer_failure, .. } = &p.hops[0].dispatch else {
        panic!("a protocol: {:?}", p.hops[0].dispatch)
    };
    assert_eq!(*member, walker::Member::SequentialForward);
    assert_eq!(producer.len(), 1);
    assert!(matches!(&consumer[0].source, ValueSource::FromResponse(_)));
    assert!(copy.is_some());
    assert_eq!(on_producer_failure, "fail-consumer");
    assert_eq!(p.hops[0].pairs_within, "fingerprint");
}

#[test]
fn steps_inside_one_pool_are_local() {
    let c = checked(&camino::Utf8PathBuf::from_path_buf(repo().join("tests/trees/serving-routes")).unwrap());
    let (rd, _) = compile(&c, "fork-a");
    let p = walker::plan::plan(&rd);
    assert_eq!(p.hops.len(), 2);
    assert!(p.hops.iter().all(|h| h.dispatch == DispatchPlan::Local));
    let ids: Vec<&str> = p.hops.iter().map(|h| h.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "hops are sorted by id");
    let kinds = walker::plan::kinds(&rd);
    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), vec!["fork", "join", "sequence", "until", "width"]);
}

#[test]
fn a_work_on_two_pools_is_one_hop_per_pair() {
    let changes = vec![("deployments/paired/deployment.yaml", "    can-run: [write-answer]\n    runs: [write-answer]", "    can-run: [read-prompt, write-answer]\n    runs: [read-prompt, write-answer]".to_string())];
    let p = plan_of("serving-walker", &changes, "paired");
    let hops: Vec<(&str, &str, bool)> = p.hops.iter().map(|h| (h.from_pool.as_str(), h.to_pool.as_str(), h.dispatch == DispatchPlan::Local)).collect();
    assert_eq!(hops, vec![("readers", "writers", false), ("writers", "writers", true)]);
    assert!(p.hops.iter().all(|h| h.id.ends_with(&format!("/{}->{}", h.from_pool, h.to_pool))));
    // One step bills the prompt, whatever pools it is walked between.
    assert_eq!(p.billing.get("prompt"), Some(&1));
}
