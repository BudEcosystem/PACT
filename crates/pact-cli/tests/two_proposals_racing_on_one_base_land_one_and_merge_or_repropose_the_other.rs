//! Two proposals racing on one base (plan §5; docs/102 §7.5 `accept`): the
//! first accepted moves the head; the second's compare-and-swap fails, and
//! it is merged onto the new head only when both are tuned or free on
//! disjoint paths — otherwise it is proposed again, naming the path the head
//! moved.
//!
//! Mutation, measured: three-way merging without comparing the paths the
//! head changed since the base (the third proposal then merges over the
//! first's value) fails this test.

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::ir::Level;
use pact_ir::optimise::{self, Ledger, Objective, Outcome};
use pact_ir::rewrite::Into;
use serde_json::{Value, json};

#[test]
fn the_first_lands_and_the_second_merges_or_is_proposed_again() {
    let f = fixture("race");
    let c = checked(&f.utf8());
    let base_ir = ir(&c);
    let base = revision(&c);
    let at = |rw: &str, path: Value| candidate(rw, Level::L3, Into::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": path}}}));
    let cands = [at("raise-the-ceiling", json!({"at-most": 6})), at("keep-a-floor", json!({"at-least": 2})), at("lower-the-ceiling", json!({"at-most": 5}))];
    let props = optimise::propose(&base_ir, &c.catalogue(), &cands, &Objective::default(), &Ledger::default(), 0);
    let by = |rw: &str| props.iter().find(|p| p.rewrite == rw).unwrap_or_else(|| panic!("{rw}")).clone();
    let (first, second, third) = (by("raise-the-ceiling"), by("keep-a-floor"), by("lower-the-ceiling"));
    assert!(first.auto_accept && second.auto_accept && third.auto_accept);
    assert!(first.base == second.base && second.base == third.base, "one base");

    let Outcome::Accepted { document, .. } = optimise::accept(&first, &base_ir.key, &evidence(&c), &Ledger::default(), 0) else {
        panic!("the first lands")
    };
    std::fs::write(f.deployment.join("deployment.yaml"), &document).unwrap();
    let head_c = checked(&f.utf8());
    let head = ir(&head_c).key;
    assert_ne!(head, base_ir.key, "the head moved");

    assert_eq!(optimise::accept(&second, &head, &evidence(&head_c), &Ledger::default(), 0).word(), "propose-again", "no base fields at hand");
    match optimise::accept_onto(&second, &base, &head, &evidence(&head_c), &Ledger::default(), 0) {
        Outcome::MergedOnto { head: onto, document, .. } => {
            assert_eq!(onto, head);
            let d: Value = serde_json::from_str(&document).unwrap();
            assert_eq!(d["replicas"]["pools"]["together"]["at-least"], 2, "the second's change");
            assert_eq!(d["replicas"]["pools"]["together"]["at-most"], 6, "the first's change, kept");
        }
        other => panic!("{:#}", other.to_json()),
    }
    match optimise::accept_onto(&third, &base, &head, &evidence(&head_c), &Ledger::default(), 0) {
        Outcome::ProposeAgain { why } => assert!(why.contains("replicas.pools.together.at-most"), "{why}"),
        other => panic!("{:#}", other.to_json()),
    }
}
