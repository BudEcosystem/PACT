//! **A unit is refused on the sum of its memory terms** (docs/101 §4.11b,
//! §8.1 R3-9.3; acceptance 22, Rust half; docs/102 §6.7).
//!
//! The memory budget is never authored. For each pool, on each device class
//! it may run on, the checker sums — in the order `spec/hardware-fit.yaml`
//! `budget:` names — the weights of the model (or of each part its work
//! `uses-part`) at the bits of the number format they are held in, each
//! memory term the engine's record gives an amount, and the device tiers of
//! the keeps the pool holds; and refuses a unit whose sum is more than
//! `devices × memory × device-fraction` under
//! `loader/a-unit-that-cannot-hold-its-model`, printing every term. A term
//! written `unknown` leaves the fit open: reported, never refused. The
//! decision is held to the `units:` rows of the same table by a unit test in
//! `hardware.rs`.
//!
//! The fixture's `pp-two` unit holds 60 GB of weights, 8 × 8 GB of cache,
//! 8 × 1 GB of working space, 1 GB of overhead and a 4 GB kept tier: 137 GB.
//! The refusal below gives it 136.5 GB, so leaving out ANY one term — the
//! smallest is 1 GB — would let it through.
//!
//! The hole, measured before: nothing summed the terms; a unit whose terms
//! came to more than its devices checked clean.
//!
//! Mutation, measured: leaving out the kept tier's term fails
//! `a_unit_one_gigabyte_short_is_refused_with_every_term`; the margin is half
//! a gigabyte and the smallest term one, so leaving out any other term fails
//! it the same way. The Python half of acceptance 22 (the same `budget:` and
//! `units:` rows read by the second port) lands with the adapters phase.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, edited_all, tree};

const TREE: &str = "serving-layouts";
const FILE: &str = "deployments/pp-two/deployment.yaml";
const RULE: &str = "loader/a-unit-that-cannot-hold-its-model";

#[test]
fn a_unit_that_holds_its_terms_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_unit_one_gigabyte_short_is_refused_with_every_term() {
    // 8 devices × 40 GB × 0.4265625 = 136.5 GB, against 137 GB of terms.
    let said = check(edited(
        TREE,
        FILE,
        "device-fraction: 0.9}",
        "device-fraction: 0.4265625}",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    for term in [
        "weights of 'big-model-a' (30B at 16 bits) 60 GB",
        "'kv' (8 × 8 GB, per device) 64 GB",
        "'activations' (8 × 1 GB, per device) 8 GB",
        "'overhead' 1 GB",
        "kept 'prefixes' on its tier 'device' 4 GB",
        "needs 137 GB",
        "one member has 136.5 GB",
    ] {
        assert!(
            said.stdout.contains(term),
            "missing {term:?}:\n{}",
            said.stdout
        );
    }
}

#[test]
fn a_term_written_unknown_is_reported_and_never_refused() {
    let said = check(edited_all(
        TREE,
        &[
            (FILE, "device-fraction: 0.9}", "device-fraction: 0.4265625}"),
            (
                "engines/token-engine.yaml",
                "amount: 1 GB\n      per: unit",
                "amount: unknown\n      per: unit",
            ),
        ],
    ));
    assert!(said.ok, "an unknown term refuses nothing:\n{}", said.stdout);
    assert_eq!(said.severity_of(RULE), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout.contains("'overhead' is `unknown`"),
        "{}",
        said.stdout
    );
}

#[test]
fn what_is_written_already_overflowing_is_refused_whatever_is_unknown() {
    let said = check(edited_all(
        TREE,
        &[
            (FILE, "device-fraction: 0.9}", "device-fraction: 0.3}"),
            (
                "engines/token-engine.yaml",
                "amount: 1 GB\n      per: unit",
                "amount: unknown\n      per: unit",
            ),
        ],
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("'overhead' unknown"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_fraction_above_all_of_a_device_is_refused() {
    let said = check(edited(
        TREE,
        FILE,
        "device-fraction: 0.9}",
        "device-fraction: 1.2}",
    ));
    assert_refused(&said, RULE);
    assert!(said.stdout.contains("at most all of it"), "{}", said.stdout);
}

#[test]
fn a_term_that_is_not_an_amount_of_memory_is_refused_where_it_is_written() {
    let said = check(edited(
        TREE,
        "engines/token-engine.yaml",
        "amount: 1 GB\n      per: unit",
        "amount: a little\n      per: unit",
    ));
    assert_refused(&said, "loader/a-memory-figure-that-does-not-read");
    assert_eq!(said.count(RULE), 0, "{}", said.stdout);
}

// The row's own memory figure. A row may say what the model needs
// (`requires.memory`) with no `size:`, or a figure larger than its size
// counts to; the budget read only `size:`, so a 900 GB model ran on one
// 80 GB device in silence. Now the larger of the two is the weights term,
// and a row with neither leaves the fit open with a note.
//
// Mutation, measured: in `hardware.rs::terms_of`, read `required` as `None`
// and the first two tests below fail; drop the `(None, None)` arm and the
// third fails.

const CHAT_A_ROW: &str = "    size:\n      value: 8B\n      provenance: {source: the model card's parameter count (illustrative)}\n";

#[test]
fn a_row_with_only_a_memory_figure_is_held_to_it() {
    let copy = serving_support::edited_example(&[
        ("catalog.yaml", CHAT_A_ROW, ""),
        ("catalog.yaml", "        value: 16 GB\n", "        value: 900 GB\n"),
    ]);
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("900 GB, its row's `requires.memory`"), "{}", out.stdout);
}

#[test]
fn a_memory_figure_larger_than_the_size_counts_to_is_the_one_held() {
    let copy = serving_support::edited_example(&[("catalog.yaml", "        value: 16 GB\n", "        value: 900 GB\n")]);
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("more than 8B at 16 bits"), "{}", out.stdout);
}

#[test]
fn a_row_with_no_figure_leaves_the_fit_open_with_a_note() {
    let copy = serving_support::edited_example(&[
        ("catalog.yaml", CHAT_A_ROW, ""),
        (
            "catalog.yaml",
            "    requires:\n      memory:\n        value: 16 GB\n        provenance: {source: the model card's weights at sixteen bits (illustrative)}\n",
            "",
        ),
    ]);
    let out = check(&copy);
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.severity_of(RULE), Some("note"), "{}", out.stdout);
    assert!(out.stdout.contains("no `size:` or `requires.memory` on its row"), "{}", out.stdout);
}

/// A kept tier on the machine's own memory is held to the machine's memory
/// (`host-memory`), as an image part on the host is.
///
/// Mutation, measured: count only `medium: device` tiers in
/// `hardware.rs::terms_of` and this test fails.
#[test]
fn a_host_tier_larger_than_the_machine_is_refused() {
    let out = check(serving_support::edited_example(&[(
        "deployments/chat-b-pd/deployment.yaml",
        "      host: {holds: 256 GiB}",
        "      host: {holds: 90000 GiB}",
    )]));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("kept 'conversations' on its tier 'host'"), "{}", out.stdout);
}
