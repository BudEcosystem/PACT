//! docs/101 §4.11g: how many adapters fit at once and how large one may be
//! are the pool's neutral settings `adapters.slots` and
//! `adapters.rank-at-most`, mapped by the engine record like any setting. A
//! pool loads no more adapters than its slots
//! (`serving/more-adapters-than-slots`), and a pool that writes `adapters:`
//! runs on an engine that lists both settings and the verbs `adapters.load`
//! and `adapters.unload` (`serving/an-engine-that-cannot`).
//!
//! Mutation, measured: comparing with `>=` fails `the_fixture_is_clean`
//! (two adapters, two slots); not reading `adapters.slots` fails
//! `more_adapters_than_slots_is_refused`; dropping the verbs from what the
//! engine must list fails `an_engine_that_cannot_unload_an_adapter_is_refused`.

mod serving_support;

use serving_support::*;

const SLOTS: &str = "serving/more-adapters-than-slots";
const CANNOT: &str = "serving/an-engine-that-cannot";
const DEPLOYMENT: &str = "deployments/assist/deployment.yaml";
const ENGINE: &str = "engines/agent-engine.yaml";

#[test]
fn the_fixture_is_clean() {
    assert_clean(&check(tree("serving-agent")));
}

#[test]
fn more_adapters_than_slots_is_refused() {
    let o = check(edited("serving-agent", DEPLOYMENT, "adapters.slots: \"2\"", "adapters.slots: \"1\""));
    assert_refused(&o, SLOTS);
    assert!(o.stdout.contains("loads 2 adapters") && o.stdout.contains("holds 1"), "{}", o.stdout);
}

#[test]
fn no_slots_written_counts_nothing() {
    assert_clean(&check(edited("serving-agent", DEPLOYMENT, "      adapters.slots: \"2\"\n", "")));
}

#[test]
fn an_engine_that_cannot_unload_an_adapter_is_refused() {
    let o = check(edited("serving-agent", ENGINE, "  adapters.unload:\n", "  memory.unload:\n"));
    assert_refused(&o, CANNOT);
    assert!(o.stdout.contains("does not list `verbs.adapters.unload`"), "{}", o.stdout);
}

#[test]
fn an_engine_that_cannot_size_its_adapters_is_refused() {
    let o = check(edited_all(
        "serving-agent",
        &[
            (ENGINE, "  adapters.rank-at-most:\n    source: the engine's manual, adapters\n    name: --max-adapter-rank\n", ""),
            (DEPLOYMENT, "      adapters.rank-at-most: \"16\"\n", ""),
        ],
    ));
    assert_refused(&o, CANNOT);
    assert!(o.stdout.contains("`settings.adapters.rank-at-most`"), "{}", o.stdout);
}
