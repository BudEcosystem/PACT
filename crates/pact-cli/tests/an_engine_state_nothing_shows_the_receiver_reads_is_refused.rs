//! **An engine's working state that nothing shows the receiver reads is
//! refused** (docs/102 §7.4 V19, §8.7 rule 13, §4.4).
//!
//! A payload an engine marks `engine-state: yes` (a request's cache) is that
//! engine's own working state: only an engine in the same state can use it.
//! V19 used to refuse a hand-on only when an attribute was known on both ends
//! and differed, so a cache handed between two engines whose page layout and
//! size nobody wrote passed as `compatible: unknown`, and a kept store was
//! never held at all. Now an `unknown` engine-state hand-on is refused
//! (`serving/ports-that-do-not-meet`), on a route step between pools and
//! from a kept store to a pool that reads it (the store's writer — its
//! `home`, else the pools that hand into it — against the reader).
//!
//! Mutation, measured: the `Compatible::Unknown` branch of `ports_meet`
//! removed fails the first test; `keeps_meet` removed fails the second.

mod render_support;
mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited_example};

const RULE: &str = "serving/ports-that-do-not-meet";

#[test]
fn a_cache_whose_page_size_only_one_end_writes_is_refused_between_pools() {
    // The edge-case overlay's two engines write their cache the same way:
    // shown compatible, clean.
    let root = render_support::overlay();
    let c = render_support::compile(&root, "two-engines-pd");
    let cut = c.json["edges"].as_array().unwrap().iter().find(|e| e["family"] == "cut").expect("a cut edge");
    assert_eq!(cut["compatible"], "yes", "{cut}");
    // One end no longer writes the page size: nothing shows the other reads it.
    let root = render_support::overlay_edited(&[(
        "deployments/two-engines-pd/deployment.yaml",
        "    settings: {cache.block-size: \"16\", cache.layout: paged}",
        "    settings: {cache.layout: paged}",
    )]);
    let out = check(&root);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("'block-size'") && out.stdout.contains("working state"), "{}", out.stdout);
    // Refused in the deployment's own file, not the package both use.
    assert!(out.stdout.contains("two-engines-pd/deployment.yaml"), "{}", out.stdout);
    assert!(!out.stdout.contains("pd-split/2/package.yaml"), "{}", out.stdout);
}

#[test]
fn a_kept_cache_read_by_a_pool_that_writes_it_otherwise_is_refused() {
    let clean = edited_example(&[]);
    assert_clean(&check(&clean));
    let root = edited_example(&[
        (
            "deployments/chat-b-pd/deployment.yaml",
            "    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on: {devices: [{class: gpu-80g}]}\n  writers:",
            "    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on: {devices: [{class: gpu-80g}]}\n    settings: {cache.block-size: \"16\"}\n  writers:",
        ),
        ("deployments/chat-b-pd/deployment.yaml", "roles: {home: readers}", "roles: {home: writers}"),
    ]);
    let out = check(&root);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("The kept store 'conversations', written by 'writers', hands on to 'readers'"), "{}", out.stdout);
}
