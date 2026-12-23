//! **A mixed pool is assigned per class** (docs/101 §4.11n; docs/102 §6.7;
//! plan §9 "mixed hardware"): a pool on `alternatives: mix` runs members on
//! several kinds of device at once, so it gets one assignment group per class
//! it lists, each with its own id, fit and platform, and the members it keeps
//! at least are dealt out round-robin over the classes in the order listed —
//! one at a time, the first class first, so the first takes the first of
//! what is left over. Nothing is lost and nothing is counted twice.
//!
//! Fixture: `tests/trees/serving-resolved/deployments/chat-mixed` — one pool
//! on a class of one platform and a class of another, at least five members.
//!
//! Mutations, measured (each in a copy of the tree, restored after; in
//! `crates/pact-loader/src/serving/resolved/assign.rs`):
//! - `classes` returning only the first class for a mixed pool: every test
//!   fails;
//! - `split` giving every class the whole count: every test but
//!   `each_class_keeps_its_own_platform_and_name_on_the_substrate` fails;
//! - `split` giving the remainder to the last classes:
//!   `the_count_is_dealt_out_in_the_order_listed`,
//!   `listing_the_classes_the_other_way_moves_the_remainder` and
//!   `a_count_of_one_leaves_the_second_class_none` fail;
//! - `candidates` sorting the classes by name across the lines (the order
//!   written ignored): `listing_the_classes_the_other_way_moves_the_remainder`
//!   fails.

mod serving_support;

use serde_json::Value;
use serving_support::*;

fn groups(path: impl AsRef<std::path::Path>) -> Vec<Value> {
    let r = compile(path);
    assert!(r.ok(), "{}", r.stderr);
    let v = r.json();
    v["pools"][0]["assignment"].as_array().unwrap().clone()
}

fn counts(groups: &[Value]) -> Vec<(String, i64)> {
    groups
        .iter()
        .map(|g| (g["class"].as_str().unwrap().to_string(), g["members-at-least"].as_i64().unwrap()))
        .collect()
}

#[test]
fn the_count_is_dealt_out_in_the_order_listed() {
    let g = groups(tree("serving-resolved").join("deployments/chat-mixed"));
    let ids: Vec<&str> = g.iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        ["chat-mixed#pool/mixed/assign/gpu-a", "chat-mixed#pool/mixed/assign/gpu-b"],
        "one group per class, sorted by id"
    );
    assert_eq!(counts(&g), [("gpu-a".into(), 3), ("gpu-b".into(), 2)], "five dealt out: 3 and 2");
    for group in &g {
        assert_eq!(group["fit"]["verdict"], "fits", "{group}");
        assert_eq!(group["spread-over"], "rack");
        assert_eq!(group["devices-per-member"], 1);
    }
}

#[test]
fn listing_the_classes_the_other_way_moves_the_remainder() {
    let swapped = edited(
        "serving-resolved",
        "deployments/chat-mixed/deployment.yaml",
        "devices: [{class: gpu-a}, {class: gpu-b}]",
        "devices: [{class: gpu-b}, {class: gpu-a}]",
    );
    let g = groups(format!("{swapped}/deployments/chat-mixed"));
    assert_eq!(
        counts(&g),
        [("gpu-a".into(), 2), ("gpu-b".into(), 3)],
        "gpu-b is listed first now, and takes the one left over"
    );
}

#[test]
fn a_count_of_one_leaves_the_second_class_none() {
    let one = edited(
        "serving-resolved",
        "deployments/chat-mixed/deployment.yaml",
        "at-least: 5",
        "at-least: 1",
    );
    let g = groups(format!("{one}/deployments/chat-mixed"));
    assert_eq!(counts(&g), [("gpu-a".into(), 1), ("gpu-b".into(), 0)]);
}

#[test]
fn each_class_keeps_its_own_platform_and_name_on_the_substrate() {
    let r = compile(tree("serving-resolved").join("deployments/chat-mixed"));
    assert!(r.ok(), "{}", r.stderr);
    let v = r.json();
    let classes = v["cluster"]["classes"].as_array().unwrap();
    for g in v["pools"][0]["assignment"].as_array().unwrap() {
        let class = classes.iter().find(|c| c["name"] == g["class"]).unwrap();
        assert!(class["platform"]["name"].is_string(), "{class}");
        assert!(class["requested-as"]["kubernetes"].is_string(), "{class}");
    }
    let platforms: Vec<&str> = v["pools"][0]["assignment"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            classes.iter().find(|c| c["name"] == g["class"]).unwrap()["platform"]["name"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(platforms, ["device-runtime", "other-runtime"], "two classes on two platforms");
    // The pool's capability key is the first class's.
    assert_eq!(v["pools"][0]["engine"]["key"]["device-class"], "gpu-a");
    assert_eq!(v["pools"][0]["engine"]["key"]["platform"]["version"], "12.4");
}

#[test]
fn the_serving_mix_fixture_splits_its_two_members_one_each() {
    let g = groups(tree("serving-mix").join("deployments/chat-mixed"));
    assert_eq!(counts(&g), [("gpu-48g".into(), 1), ("gpu-80g".into(), 1)]);
}
