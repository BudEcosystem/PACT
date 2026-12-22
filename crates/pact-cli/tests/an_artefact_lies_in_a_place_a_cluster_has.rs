//! An artefact's `found-at:` is "one of the cluster's `storage:` places and a
//! path" (`spec/schema.yaml`), and nothing held it to one: a typing slip in
//! the place loaded, and whoever came for the file found nothing there.
//!
//! Mutation, measured: `places.contains(place)` taken as always true in
//! `records.rs::check_names` fails both refusals below.

mod serving_support;

use serving_support::*;

const FILE: &str = "records/artefacts/compile-cache.yaml";
const FIRST: &str = "description: Captured graphs of moe-model-a, compiled for token-engine-b 2.1.\n";

fn found_at(place: &str) -> Outcome {
    check(edited_example(&[(FILE, FIRST, &format!("{FIRST}found-at: \"{place}\"\n"))]))
}

#[test]
fn a_place_a_cluster_declares_is_taken() {
    assert_clean(&found_at("caches:/graphs/moe-model-a"));
}

#[test]
fn a_place_no_cluster_declares_is_refused_with_the_places_there_are() {
    let out = found_at("cachs:/graphs/moe-model-a");
    assert_refused(&out, "serving/a-name-for-nothing");
    assert!(out.stdout.contains("a place named 'cachs' under `storage:`"), "{}", out.stdout);
    assert!(out.stdout.contains("`caches` or `models`"), "{}", out.stdout);
}

#[test]
fn a_path_with_no_place_is_refused() {
    let out = found_at("/graphs/moe-model-a");
    assert_refused(&out, "serving/a-name-for-nothing");
    assert!(out.stdout.contains("names no storage place before a `:`"), "{}", out.stdout);
}
