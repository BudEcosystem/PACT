//! **An image part is checked against device and host memory** (docs/101
//! §4.12e–f; acceptance 37, and the budget half of 36).
//!
//! A picture model is served as parts (`parts:` on the row, `uses-part` on
//! the work): here the prompt reader and the refiner on half a device, the
//! decoder on a machine with no device. The budget sums each pool's parts at
//! their bits, the engine's terms, and holds the terms that live on the
//! device to device memory and those that `lives-on: host` — and every term
//! on a `kind: cpu` class — to the machine's memory. Two sums, both checked.
//! The picture engine lists no `kv` term and keeps nothing that grows, so no
//! cache is ever summed for it.
//!
//! The hole, measured before: nothing summed memory at all.
//!
//! Mutation, measured: summing only device memory (dropping the host side)
//! fails `a_term_on_the_machine_is_held_to_the_machines_memory` and
//! `a_part_on_a_machine_with_no_device_is_held_to_its_memory`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, repo, tree};

const TREE: &str = "serving-image-parts";
const RULE: &str = "loader/a-unit-that-cannot-hold-its-model";

#[test]
fn a_picture_in_three_parts_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_term_on_the_machine_is_held_to_the_machines_memory() {
    // The devices still hold their 36.4 GB of 40 GB; the machine's 16 GB of
    // staging no longer fits in 12 GB.
    let said = check(edited(
        TREE,
        "clusters/site-c/cluster.yaml",
        "host-memory: 128 GB",
        "host-memory: 12 GB",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains(
            "Pool 'painters' needs 16 GB of the machine's memory on 'gpu-80g' — 'staging' 16 GB"
        ),
        "{}",
        said.stdout
    );
}

#[test]
fn a_part_on_a_machine_with_no_device_is_held_to_its_memory() {
    let said = check(edited(TREE, "catalog.yaml", "value: 80M", "value: 40B"));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains(
            "Pool 'decoders' needs 99 GB of the machine's memory on 'cpu-64g' — weights of part \
             'decoder' of 'picture-model-a' (40B at 16 bits) 80 GB + 'context' 3 GB + 'staging' 16 GB"
        ),
        "{}",
        said.stdout
    );
    assert!(
        !said.stdout.contains("kv"),
        "no cache term:\n{}",
        said.stdout
    );
}

#[test]
fn the_parts_on_half_a_device_are_held_to_half_its_memory() {
    // 9.4 GB + 24 GB of weights and 3 GB of working space: 36.4 GB, in a
    // quarter of 80 GB.
    let said = check(edited(
        TREE,
        "deployments/pictures/deployment.yaml",
        "share: 0.5}]",
        "share: 0.25}]",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains(
            "Pool 'painters' needs 36.4 GB of device memory on 'gpu-80g' — weights of part \
             'text-encoder' of 'picture-model-a' (4.7B at 16 bits) 9.4 GB + weights of part \
             'denoiser' of 'picture-model-a' (12B at 16 bits) 24 GB + 'context' 3 GB"
        ),
        "{}",
        said.stdout
    );
}

#[test]
fn an_engine_with_no_growing_cache_lists_no_kv_term() {
    let record = std::fs::read_to_string(
        repo()
            .join("tests/trees")
            .join(TREE)
            .join("engines/picture-engine.yaml"),
    )
    .unwrap();
    assert!(!record.contains("kv"), "the picture engine names no cache");
}
