//! A consumer that does not read the IR proposes nothing (plan §5;
//! `ir/an-ir-this-consumer-does-not-read`): `propose` admits the IR with
//! what it reads (`optimise::READS`) before it reads anything, so an IR of
//! another version, or one using an op namespace it does not list, gives no
//! proposal however good the candidates, and evaluating one against it says
//! why.
//!
//! Mutation, measured: dropping the admission from `propose` fails this
//! test (the candidate is proposed).

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::ir::{AN_IR_THIS_CONSUMER_DOES_NOT_READ, Level};
use pact_ir::optimise::{self, Ledger, Objective};
use pact_ir::rewrite::Into;
use serde_json::json;

#[test]
fn an_ir_of_another_version_or_namespace_proposes_nothing() {
    let f = fixture("consumer");
    let c = checked(&f.utf8());
    let good = ir(&c);
    let cand = candidate("raise-the-ceiling", Level::L3, Into::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-most": 6}}}}));
    let p = optimise::propose(&good, &c.catalogue(), std::slice::from_ref(&cand), &Objective::default(), &Ledger::default(), 0);
    assert_eq!(p.len(), 1, "the IR as built is read");

    let mut newer = good.clone();
    newer.versions.ir += 1;
    assert!(optimise::propose(&newer, &c.catalogue(), std::slice::from_ref(&cand), &Objective::default(), &Ledger::default(), 0).is_empty());
    let e = optimise::evaluate(&newer, &c.catalogue(), &c.authored, &p[0]);
    assert!(e.refusals.iter().any(|r| r.rule == AN_IR_THIS_CONSUMER_DOES_NOT_READ), "{:#}", e.to_json());

    let mut foreign = good.clone();
    foreign.versions.namespaces.insert("plugin:somewhere".into(), 3);
    assert!(optimise::propose(&foreign, &c.catalogue(), &[cand], &Objective::default(), &Ledger::default(), 0).is_empty());
}
