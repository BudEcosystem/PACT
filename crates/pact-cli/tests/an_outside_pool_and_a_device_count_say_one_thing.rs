//! **An outside pool says nothing of its machines, and a device count is
//! written once** (docs/101 §4.3, §4.11c).
//!
//! A pool marked `outside: yes` is handed work and run by someone else, so no
//! layout, device or memory check reads it. A `unit`, `runs-on`, `memory` or
//! `precision` written on it would read as checked and be checked by nobody:
//! `serving/an-outside-pool-sized-here`.
//!
//! How many devices a member has on a machine is the unit's
//! `devices-per-pod`. A device request's `count:` beside it that says another
//! number is the same fact twice, and the count used to be ignored:
//! `serving/a-device-asked-for-that-no-class-has`. With no `devices-per-pod`,
//! the count is the figure, and a count above the class's `per-node` is
//! refused at the count's own line.
//!
//! Mutation, measured: make `fit.rs::outside_pools` return at once and
//! `an_outside_pool_that_writes_its_machines_is_refused` fails; drop the
//! `count == per_pod` comparison's refusal and
//! `a_count_beside_devices_per_pod_that_disagrees_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited_example};

const CHAT_A: &str = "deployments/chat-a/deployment.yaml";
const OUTSIDE: &str = "serving/an-outside-pool-sized-here";
const DEVICE: &str = "serving/a-device-asked-for-that-no-class-has";

#[test]
fn an_outside_pool_that_writes_its_machines_is_refused() {
    let out = check(edited_example(&[(
        CHAT_A,
        "    engine: token-engine-a\n",
        "    engine: token-engine-a\n    outside: yes\n",
    )]));
    assert_refused(&out, OUTSIDE);
    assert_eq!(out.count(OUTSIDE), 2, "unit and runs-on:\n{}", out.stdout);
}

#[test]
fn a_count_beside_devices_per_pod_that_disagrees_is_refused() {
    let out = check(edited_example(&[(
        CHAT_A,
        "runs-on: {devices: [{class: gpu-80g}]}",
        "runs-on: {devices: [{class: gpu-80g, count: 64}]}",
    )]));
    assert_refused(&out, DEVICE);
    assert!(out.stdout.contains("asks for 64 of these devices"), "{}", out.stdout);
}

#[test]
fn a_count_alone_above_a_machine_is_refused_at_the_count() {
    let out = check(edited_example(&[
        (CHAT_A, "unit: {devices-per-pod: 1, parallel: {tp: 1}}", "unit: {parallel: {tp: 64}}"),
        (CHAT_A, "runs-on: {devices: [{class: gpu-80g}]}", "runs-on: {devices: [{class: gpu-80g, count: 64}]}"),
    ]));
    assert_refused(&out, DEVICE);
    assert!(out.stdout.contains("deployments/chat-a/deployment.yaml:"), "{}", out.stdout);
}

#[test]
fn a_count_that_agrees_is_clean() {
    let out = check_with(
        &["--deny-warnings"],
        edited_example(&[(
            CHAT_A,
            "runs-on: {devices: [{class: gpu-80g}]}",
            "runs-on: {devices: [{class: gpu-80g, count: 1}]}",
        )]),
    );
    assert_clean(&out);
}

// Three small closures: a pool that shares its devices with itself, a
// package used on two lines, and a device request that asks for nothing.
//
// Mutation, measured: remove each refusal (the self-share loop in
// `fit.rs::shares`, the `seen` walk in `packages.rs::deployment`, the
// `asks_nothing` branch in `fit.rs::devices_of_pool`) and the matching test
// fails.

#[test]
fn a_pool_sharing_its_devices_with_itself_is_refused() {
    let out = check(edited_example(&[(
        CHAT_A,
        "runs-on: {devices: [{class: gpu-80g}]}",
        "runs-on: {devices: [{class: gpu-80g}], shares-devices-with: [together]}",
    )]));
    assert_refused(&out, "serving/shares-over-one-device");
}

#[test]
fn a_package_used_twice_is_refused() {
    let text = std::fs::read_to_string(serving_support::example().join(CHAT_A)).unwrap();
    let line = text.lines().find(|l| l.contains("package: aggregated")).unwrap().to_string();
    let out = check(edited_example(&[(CHAT_A, &line, &format!("{line}\n{line}"))]));
    assert_refused(&out, "serving/a-package-used-twice");
}

#[test]
fn a_device_request_that_asks_for_nothing_is_refused() {
    for empty in ["[{needs: {}}]", "[{}]"] {
        let out = check(edited_example(&[(
            CHAT_A,
            "runs-on: {devices: [{class: gpu-80g}]}",
            &format!("runs-on: {{devices: {empty}}}"),
        )]));
        assert_refused(&out, DEVICE);
    }
}
