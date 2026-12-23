//! docs/102 §15 test 37 (phases 5-6, slice S4): an optimiser's patch lands
//! only by compare-and-swap on the revision it was proposed against. A
//! proposal with no base is refused (`ir/an-accept-without-a-base`); one
//! whose head is not its base is never accepted (no merge without the base's
//! fields: it is proposed again); one whose head is its base lands, and the
//! patched document is printed — never written.
//!
//! Mutation, measured: letting `accept` go on with an empty base (dropping
//! its first check) fails `a_proposal_with_no_base_is_refused` (it is
//! proposed again, not refused).

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::ir::{AN_ACCEPT_WITHOUT_A_BASE, Key};
use pact_ir::optimise::{self, Ledger, Objective, Outcome};

#[test]
fn a_patch_lands_on_its_base_and_nowhere_else() {
    let f = fixture("cas");
    let out = proposals(&f, &[]);
    let p = proposal(&out, "raise-the-ceiling");
    assert_eq!(p["auto-accept"], true, "{p:#}");
    let (id, base) = (p["id"].as_str().unwrap(), key_text(&p["base"]));
    let before = f.deployment_text();
    let (dep, obs) = (f.dep(), f.obs());

    // The head moved (another lock): never accepted.
    let moved = format!("{}@sha256:{}", p["base"]["spec"].as_str().unwrap(), "0".repeat(64));
    let run = propose(&[&dep, "--observed", &obs, "--accept", id, "--head", &moved, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.json()["outcome"]["outcome"], "propose-again", "{}", run.stdout);

    // The head is the base: it lands, as data.
    let run = propose(&[&dep, "--observed", &obs, "--accept", id, "--head", &base, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let o = &run.json()["outcome"];
    assert_eq!(o["outcome"], "accepted", "{o:#}");
    let doc: serde_json::Value = serde_json::from_str(o["document"].as_str().unwrap()).unwrap();
    assert_eq!(doc["replicas"]["pools"]["together"]["at-most"], 6);
    assert_eq!(f.deployment_text(), before, "accept writes nothing");

    // Written back, the document is the revision the outcome names.
    std::fs::write(f.deployment.join("deployment.yaml"), o["document"].as_str().unwrap()).unwrap();
    assert_eq!(ir(&checked(&f.utf8())).key.spec, o["spec"].as_str().unwrap());
}

#[test]
fn a_proposal_with_no_base_is_refused() {
    let f = fixture("no-base");
    let c = checked(&f.utf8());
    let base_ir = ir(&c);
    let cand = candidate(
        "raise-the-ceiling",
        pact_ir::ir::Level::L3,
        pact_ir::rewrite::Into::Deployment,
        DEPLOYMENT,
        serde_json::json!({"replicas": {"pools": {"together": {"at-most": 6}}}}),
    );
    let mut p = optimise::propose(&base_ir, &c.catalogue(), &[cand], &Objective::default(), &Ledger::default(), 0).remove(0);
    assert_eq!(optimise::accept(&p, &base_ir.key, &evidence(&c), &Ledger::default(), 0).word(), "accepted");
    p.base = Key::default();
    match optimise::accept(&p, &base_ir.key, &evidence(&c), &Ledger::default(), 0) {
        Outcome::Refused(r) => assert_eq!(r.rule, AN_ACCEPT_WITHOUT_A_BASE),
        other => panic!("{:#}", other.to_json()),
    }
}
