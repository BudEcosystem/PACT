//! `pact propose` (phases 5-6, slice S4) is advertised, prints its
//! proposals ranked — rank 1 first, each with its evaluation — and prints
//! the same bytes every time, as text and as JSON; a deployment with
//! nothing to propose says so and exits 0; a term it cannot minimise is a
//! misuse.
//!
//! Mutation, measured: numbering ranks from 0 fails this test. (The order
//! itself — the most saved first, an unknown term last, ties by id — is held
//! by the unit test
//! `optimise::propose::tests::the_objective_ranks_the_most_saved_first_and_unknown_last`.)

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;

#[test]
fn proposals_are_ranked_and_printed_the_same_way_every_time() {
    let usage = std::process::Command::new(env!("CARGO_BIN_EXE_pact")).arg("help").output().unwrap();
    assert!(String::from_utf8_lossy(&usage.stdout).contains("    pact propose <"), "the usage names `pact propose`");

    let f = fixture("print");
    let (dep, obs) = (f.dep(), f.obs());
    let args = [dep.as_str(), "--observed", obs.as_str(), "--minimise", "cost", "--minimise", "latency:first-reply-within"];
    let a = propose(&[&args[..], &["--json"]].concat());
    let b = propose(&[&args[..], &["--json"]].concat());
    assert_eq!(a.code, 0, "{}", a.stderr);
    assert_eq!(a.stdout, b.stdout, "byte-identical");
    let out = a.json();
    let ps = out["proposals"].as_array().unwrap();
    assert!(!ps.is_empty());
    for (i, p) in ps.iter().enumerate() {
        assert_eq!(p["rank"], i + 1);
        assert!(p["evaluation"]["gate"].is_string() && p["base"] == out["base"], "{p:#}");
    }
    let text_a = propose(&args);
    let text_b = propose(&args);
    assert_eq!(text_a.stdout, text_b.stdout);
    assert!(text_a.stdout.contains("best first"), "{}", text_a.stdout);
    assert!(text_a.stdout.contains("  1. "), "{}", text_a.stdout);
}

#[test]
fn nothing_to_propose_is_said_and_a_bad_term_is_a_misuse() {
    let f = fixture("nothing");
    // No observed state: no measured condition holds, so no rewrite applies.
    let run = propose(&[&f.dep()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("nothing to propose"), "{}", run.stdout);
    let run = propose(&[&f.dep(), "--minimise", "speed"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("cli/a-term-that-is-not-one"), "{}", run.stderr);
    let run = propose(&[&f.dep(), "--accept", "x"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("cli/an-accept-without-a-head"), "{}", run.stderr);
}
