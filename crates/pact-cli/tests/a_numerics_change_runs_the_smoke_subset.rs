//! docs/102 §6.11 (`exact-up-to-numerics`: device class, platform, layout,
//! kernel-relevant settings, engine build → smoke subset) and §10 "mixed
//! NVIDIA and AMD pool … smoke gate".
//!
//! r1 of `chat-b-pd` runs, gated. Its writers' layout moves from two
//! devices to four; or its writers are spread over two device classes of
//! two platforms (`alternatives: mix`). Neither makes work approximate:
//! the order of the arithmetic may change, so the smoke subset runs, dark.
//! A smoke run under the key passes it; a full one does too.
//!
//! Mutation measured: ignoring the device classes a pool is assigned to
//! fails `a_mixed_vendor_pool_runs_the_smoke_subset` (need none); running
//! the full suite for numerics (`spec/serving-gate.yaml`'s row written
//! `full`) fails both. That numerics never hold for work derived `exact` is
//! `gate::facts`'s unit test.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::gate::{GateNeed, VerdictState};

const WIDER: (&str, &str, &str) = (
    TARGET,
    "  writers:\n    engine: token-engine-b\n    models: [chat-model-b]\n    precision: {weights: fp8}\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}",
    "  writers:\n    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {devices-per-pod: 4, parallel: {tp: 4}}",
);

const OTHER_CLASS: (&str, &str, &str) = (
    "clusters/site-a/cluster.yaml",
    "sharing:",
    "  gpu-80g-b:\n    kind: gpu\n    per-node: 8\n    scale-up: 8\n    memory: 80 GB\n    host-memory: 1024 GB\n    facts:\n      number-formats: \"bf16 fp8\"\n    platform: {name: other-runtime, version: \"6.2\"}\n    requested-as: {kubernetes: example.com/other-accelerator, bare-metal: OTHER_VISIBLE_DEVICES}\n    node-labels: {example.com/device-class: gpu-80g-b}\nsharing:",
);
const OTHER_PLATFORM: (&str, &str, &str) = (
    "engines/token-engine-b.yaml",
    "  - {platform: device-runtime, range: \">=12.0\"}\n",
    "  - {platform: device-runtime, range: \">=12.0\"}\n  - {platform: other-runtime, range: \">=6.0\"}\n",
);
const MIXED: (&str, &str, &str) = (
    TARGET,
    "    precision: {weights: fp8}\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on: {devices: [{class: gpu-80g}]}",
    "    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on:\n      devices: [{class: gpu-80g}, {class: gpu-80g-b}]\n      alternatives: mix",
);

fn smoke(s: &mut Scene, why: &str) {
    s.pass_running();
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Smoke, true), "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.starts_with("numerics-change: ") && r.contains(why)), "{:#}", d.to_json());
    assert!(!d.reasons.iter().any(|r| r.starts_with("class-worsens")), "{:#}", d.to_json());
    assert_eq!(d.verdict, VerdictState::Missing);
    let key = s.key();
    s.verdict("r2-smoke", &key, "smoke", true, &[("refund-desk", true, &[])]);
    assert_eq!(s.decide().verdict, VerdictState::Passed);
}

#[test]
fn a_layout_change_runs_the_smoke_subset() {
    let mut s = Scene::new(&[FP8], &[WIDER]);
    smoke(&mut s, "layout");
}

#[test]
fn a_mixed_vendor_pool_runs_the_smoke_subset() {
    let mut s = Scene::new(&[FP8, OTHER_CLASS, OTHER_PLATFORM], &[MIXED, OTHER_CLASS, OTHER_PLATFORM]);
    smoke(&mut s, "device classes");
}
