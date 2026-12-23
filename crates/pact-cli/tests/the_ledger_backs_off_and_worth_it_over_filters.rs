//! The proposal ledger and `worth-it-over` keep the optimiser from churning
//! (docs/102 §7.5, §13 R6). A patch the ledger turned down on this base and
//! load envelope is not proposed again before its back-off (`first: 1h`,
//! doubling per attempt) is over; `--accept` with `--ledger` and `--into`
//! records the outcome and writes the ledger there, nothing else. A
//! proposal whose predicted saving is known and below the deployment's
//! `revision.worth-it-over` is not put to its owner; one whose saving is
//! unknown is.
//!
//! Mutation, measured: holding back on `(base, patch)` alone, without the
//! load envelope, fails the first test (the `peak` entry holds it back);
//! keeping a proposal whose known worth is below the floor fails the
//! second.

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::optimise;

fn ids(out: &serde_json::Value) -> Vec<String> {
    out["proposals"].as_array().unwrap().iter().map(|p| p["rewrite"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_turned_down_patch_waits_out_its_back_off() {
    let f = fixture("ledger");
    let out = proposals(&f, &[]);
    let p = proposal(&out, "raise-the-ceiling");
    assert_eq!(p["load"], "unstated");
    let template = std::fs::read_to_string(repo().join("tests/trees/serving-optimiser/ledgers/turned-down-once.yaml")).unwrap();
    let ledger = f.root.join("ledgers/turned-down-once.yaml");
    let write = |load: &str| {
        std::fs::write(&ledger, template.replace("BASE", &key_text(&p["base"])).replace("PATCH", p["patch"]["digest"].as_str().unwrap()).replace("load: unstated", &format!("load: {load}")))
            .unwrap();
    };
    let l = ledger.to_string_lossy().into_owned();

    write("peak");
    assert!(ids(&proposals(&f, &["--ledger", &l, "--at", "1200"])).contains(&"raise-the-ceiling".to_string()), "another load envelope holds nothing back");
    write("unstated");
    assert!(!ids(&proposals(&f, &["--ledger", &l, "--at", "1200"])).contains(&"raise-the-ceiling".to_string()), "held back for the first hour");
    assert!(ids(&proposals(&f, &["--ledger", &l, "--at", "4600"])).contains(&"raise-the-ceiling".to_string()), "proposed again once it is over");

    // An accept says it is held back, and records nothing it did not decide.
    let into = f.root.join("written");
    let (dep, obs, into_s) = (f.dep(), f.obs(), into.to_string_lossy().into_owned());
    let run = propose(&[&dep, "--observed", &obs, "--accept", p["id"].as_str().unwrap(), "--head", &key_text(&p["base"]), "--ledger", &l, "--at", "1200", "--into", &into_s, "--json"]);
    assert_eq!(run.json()["outcome"]["outcome"], "propose-again", "{}", run.stdout);
    let after = optimise::read_ledger(&std::fs::read_to_string(into.join("turned-down-once.yaml")).unwrap(), "l").unwrap();
    assert_eq!(after.entries.len(), 1, "a propose-again records nothing");

    // Once the back-off is over it lands, and the ledger says so.
    let run = propose(&[&dep, "--observed", &obs, "--accept", p["id"].as_str().unwrap(), "--head", &key_text(&p["base"]), "--ledger", &l, "--at", "4600", "--into", &into_s, "--json"]);
    assert_eq!(run.json()["outcome"]["outcome"], "accepted", "{}", run.stdout);
    let after = optimise::read_ledger(&std::fs::read_to_string(into.join("turned-down-once.yaml")).unwrap(), "l").unwrap();
    assert_eq!(after.entries.len(), 2);
    assert_eq!(after.entries[1].outcome, "accepted");
    assert_eq!(after.entries[1].attempts, 2);
    assert!(!std::fs::read_to_string(&ledger).unwrap().contains("accepted"), "the ledger read is not written over");
}

#[test]
fn a_known_saving_below_the_floor_is_not_put_to_its_owner() {
    let f = fixture("worth");
    // Minimising cost: nothing predicts it, so every worth is unknown and
    // every proposal is put to its owner.
    let all = ids(&proposals(&f, &["--minimise", "cost"]));
    assert_eq!(all.len(), 6, "{all:?}");
    // Minimising the first reply: the tuned and free values are predicted
    // to save nothing (a known worth of 0, under the floor of 0.1); the
    // model change's saving is not known.
    let out = proposals(&f, &["--minimise", "latency:first-reply-within"]);
    assert_eq!(out["worth-it-over"], 0.1);
    let kept = ids(&out);
    assert!(kept.contains(&"another-model".to_string()), "{kept:?}");
    assert!(!kept.contains(&"raise-the-ceiling".to_string()), "{kept:?}");
    for p in out["proposals"].as_array().unwrap() {
        assert!(p["worth"].is_null() || p["worth"].as_f64().unwrap() >= 0.1, "{p:#}");
    }
}
