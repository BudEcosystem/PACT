//! **One quantity, one price** (docs/101 §4.12g, acceptance 39; R61).
//!
//! `model-cost.per` prices a model in whatever it is billed in — a picture, a
//! second of sound — in the one vocabulary of quantities. The four per-million
//! token prices stay exactly what they were. So a token of text has one price
//! already, and `per.text-tokens` beside `input-per-mtok` or
//! `output-per-mtok` (or `per.cached-text-tokens` beside
//! `cache-read-per-mtok`) is a second one, free to disagree about what a caller
//! is charged: `loader/two-prices-for-one-thing`. The rule holds on a host's
//! catalogue and on a workspace's own rows alike.
//!
//! The hole, measured before: `rows::check` and `rows::check_workspace` were
//! empty, and `per: {text-tokens: 0.0000002 USD}` beside `input-per-mtok:
//! 0.20 USD` loaded clean in both.
//!
//! Mutation, measured: make `rows::prices` return at its first line and the
//! four `…_is_refused` tests fail (each check passes). Drop
//! `"output-per-mtok"` from `PRICED_TWICE` and
//! `a_text_price_beside_only_an_output_price_is_refused` fails alone.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check_with, edited, edited_all, tree};

const CATALOGUE: &str = "serving-rows";
const WORKSPACE: &str = "serving-in-a-workspace";
const TWO_PRICES: &str = "loader/two-prices-for-one-thing";

fn refused_once(path: &str) {
    let said = check_with(&[], path);
    assert_refused(&said, TWO_PRICES);
    assert_eq!(said.count(TWO_PRICES), 1, "{}", said.stdout);
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
}

#[test]
fn a_price_per_picture_with_no_token_price_is_clean() {
    // `paint-model-a` writes only `per: {images: 0.003 USD}`, and
    // `chat-model-a` writes its token prices with `per: {audio-seconds: unknown}`.
    assert_clean(&check_with(&["--deny-warnings"], tree(CATALOGUE)));
}

#[test]
fn a_price_per_picture_nobody_has_published_is_clean() {
    let path = edited(CATALOGUE, "catalog.yaml", "images: 0.003 USD", "images: unknown");
    assert_clean(&check_with(&[], &path));
}

#[test]
fn a_text_price_beside_the_per_million_prices_is_refused() {
    let path = edited(
        CATALOGUE,
        "catalog.yaml",
        "        audio-seconds: unknown",
        "        text-tokens: 0.0000002 USD",
    );
    refused_once(&path);
}

#[test]
fn a_text_price_beside_only_an_output_price_is_refused() {
    let path = edited_all(
        CATALOGUE,
        &[
            ("catalog.yaml", "      input-per-mtok: 0.20 USD\n", ""),
            ("catalog.yaml", "        audio-seconds: unknown", "        text-tokens: 0.0000002 USD"),
        ],
    );
    refused_once(&path);
}

#[test]
fn a_cached_text_price_beside_the_cache_read_price_is_refused() {
    let path = edited(
        CATALOGUE,
        "catalog.yaml",
        "        audio-seconds: unknown",
        "        cached-text-tokens: 0.00000005 USD",
    );
    refused_once(&path);
}

#[test]
fn a_workspace_row_priced_per_picture_is_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(WORKSPACE)));
}

#[test]
fn a_workspace_row_priced_twice_is_refused() {
    let path = edited(
        WORKSPACE,
        "models/catalog.yaml",
        "        images: unknown",
        "        text-tokens: 0.0000001 USD",
    );
    refused_once(&path);
}

/// A price per unit (`cost.per`) reads as money, the way a cost ceiling is
/// read, or as `unknown` (docs/101 §4.12g).
///
/// Mutation, measured: skip the money reading in `rows::prices` and this
/// test fails.
#[test]
fn a_price_that_is_not_money_is_refused() {
    for bad in ["lots of money", "-5 USD"] {
        let out = serving_support::check(serving_support::edited_example(&[(
            "catalog.yaml",
            "per: {questions: 0.0001 USD}",
            &format!("per: {{questions: {bad}}}"),
        )]));
        serving_support::assert_refused(&out, "loader/a-price-that-does-not-read");
    }
    let out = serving_support::check(serving_support::edited_example(&[(
        "catalog.yaml",
        "per: {questions: 0.0001 USD}",
        "per: {questions: unknown}",
    )]));
    assert!(out.ok, "{}", out.stdout);
}
