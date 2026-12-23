//! What the review of phases 5–6 found the optimiser landing that it could
//! not hold, each now refused (docs/102 §7.5; §15 tests 37–38):
//!
//! - a `free` value auto-accepted on a move of 0 from a predictor that never
//!   reads the path the patch writes (admission at 1% of memory landed with
//!   no gate and no person);
//! - a `tuned` value whose decision writes no `within:` range, auto-accepted
//!   at any value;
//! - a record patch against a moved head put to its owner as if current,
//!   rather than proposed again;
//! - a patch that changes nothing (the value already there) put forward;
//! - a proposal id that names no base, so an id reviewed at one revision
//!   lands at another;
//! - a proposal its own evaluation refuses, still shown `auto-accept`.
//!
//! Each test fails without its fix (mutations measured: the margin counting
//! any predictor's move; `blockers` with no `else` for a tuned path; the
//! `into != deployment` branch before the head/base comparison; no no-op
//! check in `propose`; the id without its base; the JSON printing
//! `auto-accept` as `propose` set it).

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use serde_json::json;

fn edit(f: &Fixture, file: &str, from: &str, to: &str) {
    let p = f.root.join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
    std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
}

fn accept(f: &Fixture, id: &str, head: &str) -> serde_json::Value {
    let (dep, obs) = (f.dep(), f.obs());
    let run = propose(&[&dep, "--observed", &obs, "--accept", id, "--head", head, "--json"]);
    assert_eq!(run.code, 0, "{}\n{}", run.stdout, run.stderr);
    run.json()["outcome"].clone()
}

#[test]
fn a_free_value_lands_alone_only_on_a_prediction_that_reads_it() {
    let f = fixture("free-margin");
    edit(&f, "rewrites/looser-admission.yaml", "route: {admits: {memory-under: 0.95}}", "route: {admits: {memory-under: 0.01}}");
    f.observe_again();
    let out = proposals(&f, &[]);
    let p = proposal(&out, "looser-admission");
    // The only predictor of `first-reply-within` copies a measurement onto
    // both sides: it moves 0, and it never reads `route.admits`.
    assert!(p["predicted"].as_array().unwrap().iter().any(|x| x["model"] == "measured-elsewhere@1" && x["high"] == json!(0.0)), "{p:#}");
    assert_eq!(p["auto-accept"], false, "{p:#}");
    assert_eq!(p["merged-by"]["by"], "field-owner");
    let o = accept(&f, p["id"].as_str().unwrap(), &key_text(&p["base"]));
    assert_eq!(o["outcome"], "needs-owner", "{o:#}");
    assert_eq!(o["paths"], json!(["route.admits.memory-under"]));
}

#[test]
fn a_tuned_value_with_no_range_never_lands_alone() {
    let f = fixture("no-within");
    edit(&f, "deployments/tuned-chat/deployment.yaml", "    law: target-track\n    within: [2, 8]\n", "    law: target-track\n");
    edit(&f, "rewrites/raise-the-ceiling.yaml", "at-most: 6", "at-most: 100000");
    f.observe_again();
    let out = proposals(&f, &[]);
    let p = proposal(&out, "raise-the-ceiling");
    assert_eq!(p["auto-accept"], false, "{p:#}");
    let o = accept(&f, p["id"].as_str().unwrap(), &key_text(&p["base"]));
    assert_eq!(o["outcome"], "needs-owner", "{o:#}");
}

#[test]
fn a_record_patch_against_a_moved_head_is_proposed_again() {
    let f = fixture("record-cas");
    let out = proposals(&f, &[]);
    let p = proposal(&out, "quicker-picker");
    let moved = format!("sha256:{}@sha256:{}", "1".repeat(64), "2".repeat(64));
    let o = accept(&f, p["id"].as_str().unwrap(), &moved);
    assert_eq!(o["outcome"], "propose-again", "{o:#}");
    assert!(o["why"].as_str().unwrap().contains(&moved), "{o:#}");
    let o = accept(&f, p["id"].as_str().unwrap(), &key_text(&p["base"]));
    assert_eq!(o["outcome"], "needs-owner", "on its base, a record patch goes to the platform team: {o:#}");
    assert_eq!(o["merged-by"]["by"], "platform-team");
}

#[test]
fn a_patch_that_changes_nothing_is_not_proposed() {
    let f = fixture("no-op");
    edit(&f, "rewrites/raise-the-ceiling.yaml", "at-most: 6", "at-most: 4");
    f.observe_again();
    let out = proposals(&f, &[]);
    assert!(out["proposals"].as_array().unwrap().iter().all(|p| p["rewrite"] != "raise-the-ceiling"), "the value already there: {out:#}");
    // A patch that writes no field at all is an IR-only rewrite.
    edit(&f, "rewrites/keep-a-floor.yaml", "replicas: {pools: {together: {at-least: 2}}}", "replicas: {pools: {together: {}}}");
    let run = serving_support_check(&f);
    assert!(run.contains("serving/an-ir-only-rewrite"), "{run}");
}

fn serving_support_check(f: &Fixture) -> String {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_pact")).args(["check", &f.root.to_string_lossy()]).output().unwrap();
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

#[test]
fn an_id_names_the_base_it_was_reviewed_against() {
    let f = fixture("id-base");
    let out = proposals(&f, &[]);
    let p = proposal(&out, "raise-the-ceiling");
    let id = p["id"].as_str().unwrap().to_string();
    assert!(id.rsplit_once('@').is_some_and(|(_, b)| b.len() == 12), "{id}");
    // An unrelated field moves: the catalogue is at another revision.
    edit(&f, "deployments/tuned-chat/deployment.yaml", "per-word-under: 50ms", "per-word-under: 60ms");
    f.observe_again();
    let now = proposals(&f, &[]);
    let again = proposal(&now, "raise-the-ceiling");
    assert_ne!(again["id"], p["id"], "another base, another id");
    let o = accept(&f, &id, &key_text(&again["base"]));
    assert_eq!(o["outcome"], "propose-again", "the id reviewed at the old base lands nothing at the new: {o:#}");
    let why = o["why"].as_str().unwrap();
    assert!(why.contains("was proposed against the base") && why.contains(&key_text(&again["base"])), "{why}");
}

#[test]
fn a_proposal_its_evaluation_refuses_is_never_shown_as_auto_accept() {
    let f = fixture("alias");
    // `settings: {batch: {max-running: …}}` spells the decided dotted path
    // `pools.together.settings.batch.max-running` as nested keys: the patch
    // does not check.
    edit(&f, "rewrites/bigger-batches.yaml", "settings: {batch.max-running: \"192\"}", "settings: {batch: {max-running: \"64\"}}");
    f.observe_again();
    let out = proposals(&f, &[]);
    let p = proposal(&out, "bigger-batches");
    assert!(!p["evaluation"]["refusals"].as_array().unwrap().is_empty(), "{p:#}");
    assert_eq!(p["auto-accept"], false, "{p:#}");
    assert_ne!(p["merged-by"]["by"], "auto", "{p:#}");
}
