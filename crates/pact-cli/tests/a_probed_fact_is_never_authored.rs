//! Docs/101 §12 test 29 (§4.11c): what a probe finds on the machines — a
//! driver version, devices seen — is written by the probe into
//! `clusters/<c>/probed.yaml`, under `facts:`, and never typed by hand into
//! the cluster record. `cluster.yaml` has no field for it, so strict decoding
//! refuses `driver-version:` there; `probed.yaml` takes any fact.
//!
//! No code backs this: the schema declares no such field on `cluster`, and
//! `probed` is its own group. Measured: the first mutation is refused by
//! `schema/unknown-field`, once, and nothing else.
//!
//! Mutation, measured (the docs' own): declaring `driver-version: text` on
//! the `cluster` group of `spec/schema.yaml` fails
//! `a_driver_version_typed_into_the_cluster_record_is_refused`.

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";

/// The fixture's `clusters/site-b/probed.yaml` holds `facts: {driver-version:
/// "550.54", …}`.
#[test]
fn a_probed_fact_beside_the_cluster_loads() {
    assert_clean(&check(tree(TREE)));
}

/// Mutation: `cluster.yaml` gains `driver-version: "550.54"`.
#[test]
fn a_driver_version_typed_into_the_cluster_record_is_refused() {
    let out = check(edited(
        TREE,
        "clusters/site-b/cluster.yaml",
        "profile: site-b\n",
        "profile: site-b\ndriver-version: \"550.54\"\n",
    ));
    assert_refused(&out, "schema/unknown-field");
    assert_eq!(
        out.told.len(),
        1,
        "one mistake, one message:\n{}",
        out.stdout
    );
    assert!(out.stdout.contains("cluster.yaml:"), "{}", out.stdout);
}

/// Mutation: the probe's `facts:` written straight under `probed.yaml`'s top,
/// outside `facts:`, which the probe's group has no field for.
#[test]
fn a_fact_outside_facts_is_refused_even_in_the_probes_file() {
    let out = check(edited(
        TREE,
        "clusters/site-b/probed.yaml",
        "facts:\n  driver-version: \"550.54\"\n",
        "driver-version: \"550.54\"\nfacts:\n",
    ));
    assert_refused(&out, "schema/unknown-field");
}

// The two bypasses the first mutation left open, closed by
// `serving/a-probed-fact-typed-by-hand` (`records.rs::check_probed`).
// Mutation, measured: make `check_probed` return at once and both tests
// below fail.

const BY_HAND: &str = "serving/a-probed-fact-typed-by-hand";

/// A device class's `facts:` holding a fact only a probe can know.
#[test]
fn a_driver_version_typed_into_a_device_class_is_refused() {
    let out = check(edited_example(&[(
        "clusters/site-a/cluster.yaml",
        "      number-formats: \"bf16 fp8 q8_0\"\n",
        "      number-formats: \"bf16 fp8 q8_0\"\n      driver-version: \"550.54\"\n",
    )]));
    assert_refused(&out, BY_HAND);
    assert!(out.stdout.contains("'driver-version'"), "{}", out.stdout);
    // A fact the probe's own file holds is the probe's too.
    let out = check(edited_example(&[(
        "clusters/site-a/cluster.yaml",
        "      number-formats: \"bf16 fp8 q8_0\"\n",
        "      number-formats: \"bf16 fp8 q8_0\"\n      machines-count: \"8\"\n",
    ), (
        "clusters/site-a/probed.yaml",
        "  machines-seen: \"8\"\n",
        "  machines-seen: \"8\"\n  machines-count: \"8\"\n",
    )]));
    assert_refused(&out, BY_HAND);
}

/// The probe's findings written inline in `cluster.yaml`, with no
/// `probed.yaml` beside it.
#[test]
fn a_probed_section_written_inside_the_cluster_record_is_refused() {
    let copy = edited_example(&[(
        "clusters/site-a/cluster.yaml",
        "profile: site\n",
        "profile: site\nprobed: {probed-at: x, facts: {devices-seen: \"8\"}}\n",
    )]);
    std::fs::remove_file(std::path::Path::new(&copy).join("clusters/site-a/probed.yaml")).unwrap();
    let out = check(&copy);
    assert_refused(&out, BY_HAND);
    assert_eq!(out.told.len(), 1, "one mistake, one message:\n{}", out.stdout);
}

#[test]
fn the_worked_catalogue_s_probe_file_and_device_facts_load_clean() {
    assert_clean(&check_with(&["--deny-warnings"], example()));
}
