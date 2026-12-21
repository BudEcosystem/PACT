//! **A platform the engine does not run on** (docs/102 §4.5, the
//! `platform-plugin@version` part of the capability key; plan §10 item 4):
//! the platform part of a pool's key is filled from the `platform:` of the
//! device class it is placed on, and a pool on a class whose platform the
//! engine's `platforms:` ranges exclude — no range names that platform, or
//! none of those that do admits its version — is refused as
//! `serving/a-platform-the-engine-does-not-run-on`, at the device line.
//! Decided on the engine record's basis: a baseline record's refusal is a
//! note.
//!
//! Fixture: `tests/trees/serving-resolved/deployments/chat-mixed` — one pool
//! on `gpu-a` (device-runtime 12.4) and `gpu-b` (other-runtime 3.1); the
//! engine runs on device-runtime from 12.0 and other-runtime from 3.0.
//!
//! Mutations, measured (each in a copy of the tree, restored after; in
//! `crates/pact-loader/src/serving/resolved/check.rs` unless named):
//! - `excluded` ignoring the version (a named platform always admitted):
//!   `a_version_below_the_range_is_refused` and
//!   `a_baseline_record_only_says_so` fail;
//! - `excluded` admitting a platform no range names:
//!   `a_platform_no_range_names_is_refused` fails;
//! - the refusal not decided on the record's basis:
//!   `a_baseline_record_only_says_so` fails;
//! - `tokens::key` leaving the platform out (`resolved/tokens.rs`):
//!   `the_key_holds_the_platform_of_the_class` fails.

mod serving_support;

use serving_support::*;

const ENGINE: &str = "engines/token-engine.yaml";

#[test]
fn the_key_holds_the_platform_of_the_class() {
    assert_clean(&check(tree("serving-resolved")));
    let r = compile(tree("serving-resolved").join("deployments/chat-mixed"));
    assert!(r.ok(), "{}", r.stderr);
    let key = &r.json()["pools"][0]["engine"]["key"];
    assert_eq!(key["platform"]["name"], "device-runtime");
    assert_eq!(key["platform"]["version"], "12.4");
    assert_eq!(key["device-class"], "gpu-a");
    assert_eq!(key["build"], "1.0");
}

#[test]
fn a_version_below_the_range_is_refused() {
    let newer = edited("serving-resolved", ENGINE, "range: \">=3.0\"", "range: \">=4.0\"");
    let out = check(&newer);
    assert_refused(&out, "serving/a-platform-the-engine-does-not-run-on");
    assert_eq!(out.count("serving/a-platform-the-engine-does-not-run-on"), 1, "gpu-b only: {}", out.stdout);
    assert!(out.stdout.contains("'gpu-b', whose platform is other-runtime 3.1"), "{}", out.stdout);
    assert!(out.stdout.contains(">=4.0"), "names the range: {}", out.stdout);
    assert!(out.stdout.contains("deployments/chat-mixed/deployment.yaml"), "at the device line: {}", out.stdout);
}

#[test]
fn a_platform_no_range_names_is_refused() {
    let one = edited(
        "serving-resolved",
        ENGINE,
        "  - {platform: other-runtime, range: \">=3.0\"}\n",
        "",
    );
    let out = check(&one);
    assert_refused(&out, "serving/a-platform-the-engine-does-not-run-on");
    assert!(out.stdout.contains("lists no range of 'other-runtime'"), "{}", out.stdout);
    // An engine that lists no platforms says nothing either way.
    let none = edited_all(
        "serving-resolved",
        &[(
            ENGINE,
            "platforms:\n  - {platform: device-runtime, range: \">=12.0\"}\n  - {platform: other-runtime, range: \">=3.0\"}\n",
            "",
        )],
    );
    assert_eq!(check(&none).count("serving/a-platform-the-engine-does-not-run-on"), 0);
}

#[test]
fn a_baseline_record_only_says_so() {
    let baseline = edited_all(
        "serving-resolved",
        &[
            (ENGINE, "range: \">=3.0\"", "range: \">=4.0\""),
            (ENGINE, "record-basis: exact", "record-basis: baseline"),
        ],
    );
    let out = check(&baseline);
    assert!(out.count("serving/a-platform-the-engine-does-not-run-on") >= 1, "{}", out.stdout);
    assert_eq!(out.severity_of("serving/a-platform-the-engine-does-not-run-on"), Some("note"), "{}", out.stdout);
}
