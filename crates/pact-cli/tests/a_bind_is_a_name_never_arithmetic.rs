//! **A bind is a name, never arithmetic** (docs/102 §12 price 4: no
//! expression language; plan §4.3, §5).
//!
//! A rewrite names what its patch refers to — `matched.pool`,
//! `fact.unit.devices-per-pod` — and the patch writes `bind:<name>` where
//! that value goes. Nothing is worked out: `bind:width*2`, `2*bind:width`, a
//! `bind:` of a name the rewrite does not bind, a bound name that is an
//! expression (`fact.unit.devices-per-pod*2`, `matched.pool + 1`), or a key
//! `bind:pool-2x` of no bound name is refused
//! (`serving/a-bind-that-is-not-a-name`). What the matcher binds goes into
//! the patch exactly as the record holds it.

mod serving_support;

use camino::Utf8PathBuf;
use pact_control::observed::MetricSample;
use pact_ir::ir::Level;
use pact_ir::rewrite::enumerate;
use pact_ir::testing::IrBuilder;
use serde_json::json;
use serving_support::{assert_clean, assert_refused, check_with, copy_tree, example, fresh, repo};

const RULE: &str = "serving/a-bind-that-is-not-a-name";

const BASE: &str = "\
description: Name the width.
matches: {node: flow.ask, kind: decode, pool-has: {model.routed-experts: present}}
binds: {pool: matched.pool, width: fact.unit.devices-per-pod}
applies-when:
  - {fact: model.routed-experts, more-than: \"8\"}
produces:
  into: deployment
  patch:
    pools: {\"bind:pool\": {settings: {batch.max-running: \"bind:width\"}}}
";

fn with(text: &str) -> Utf8PathBuf {
    let dst = fresh("bind-name");
    copy_tree(&example(), &dst);
    std::fs::create_dir_all(dst.join("rewrites")).unwrap();
    std::fs::write(dst.join("rewrites/name-the-width.yaml"), text).unwrap();
    Utf8PathBuf::from_path_buf(dst).unwrap()
}

fn case(from: &str, to: &str) -> Utf8PathBuf {
    assert!(BASE.contains(from), "the case drifted: {from:?}");
    with(&BASE.replacen(from, to, 1))
}

/// Every way of writing arithmetic, or a name nothing binds, is refused.
///
/// Mutation, measured: holding a patch value only to begin with
/// `bind:<a bound name>` (a prefix, not the whole value) fails the
/// `bind:width*2` case; not reading bound names as references fails the
/// `fact.…*2` case; not checking a patch's keys fails the last case.
#[test]
fn arithmetic_or_an_unbound_name_is_refused() {
    assert_clean(&check_with(&["--deny-warnings"], with(BASE)));
    for (from, to) in [
        ("\"bind:width\"}", "\"bind:width*2\"}"),
        ("\"bind:width\"}", "\"2*bind:width\"}"),
        ("\"bind:width\"}", "\"bind:height\"}"),
        ("width: fact.unit.devices-per-pod}", "width: fact.unit.devices-per-pod*2}"),
        ("pool: matched.pool,", "pool: matched.pool + 1,"),
        ("pool: matched.pool,", "pool: \"bind:other\","),
        ("{\"bind:pool\":", "{\"bind:pool-2x\":"),
    ] {
        let out = check_with(&[], case(from, to));
        assert_refused(&out, RULE);
    }
}

/// The value bound goes into the patch as it is: `width` is the pool's
/// `devices-per-pod` as written (8), not worked out from it.
///
/// Mutation, measured: reading a bound fact as text writes `"8"` and fails
/// the assertion.
#[test]
fn a_bound_value_is_copied_as_it_is() {
    let root = with(BASE);
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let ir = IrBuilder::new("moe-pd").node("moe-pd#work/write-answer", Level::L3, "flow.ask").kind("moe-pd#work/write-answer", "decode").build();
    let none: [MetricSample; 0] = [];
    let found = enumerate(&ir, &c.catalogue(), &none);
    let mine: Vec<_> = found.iter().filter(|c| c.rewrite == "name-the-width").collect();
    assert_eq!(mine.len(), 1, "{found:#?}");
    assert_eq!(mine[0].patch.body, json!({"pools": {"writers": {"settings": {"batch.max-running": 8}}}}));
}
