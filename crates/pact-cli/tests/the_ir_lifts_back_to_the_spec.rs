//! **The IR lifts back to the spec** (docs/102 §15 test 35, §7.4 V16:
//! `lift(lower(spec)) == spec`; plan §4.1, slice S1).
//!
//! The optimiser IR is built on top of the resolved deployment, whose fields
//! table phase 2 already lifts back to the merged deployment
//! (`the_resolved_deployment_lifts_back_to_the_merged_spec`). Every L2–L4
//! node and hyperedge of the IR keeps the rows of that table it holds (its
//! `spec` attribute); lifting the IR is taking those rows back. When they are
//! the fields table's written rows, row for row, phase 2's lift turns them
//! into the merged deployment — so the IR lifts back to the spec without a
//! second lift to drift from the first. Held here:
//!
//! - on every deployment and package fixture of `examples/serving` (and of
//!   `tests/trees/serving-ir` laid over it), in memory: the IR carries no
//!   refusal and lifts back row for row (`structure::lifts_back`);
//! - through the binary: the rows `pact ir --json` holds are the written
//!   rows `pact compile` prints, for every deployment of the worked
//!   catalogue;
//! - an IR changed and not its spec — a row's value moved, a holder taken
//!   out — is refused by the IR's own invariants
//!   (`ir/a-lift-that-is-not-the-spec`), and an IR-only rewrite (a rewrite
//!   record whose `produces` writes no spec patch) is refused by `pact check`
//!   before it is ever enumerated (`serving/an-ir-only-rewrite`, slice S3's
//!   rule; passes once S3's rule is in, which it is at the time of writing).
//!
//! Mutations, measured:
//! - `build/lower.rs` placing no row whose path no `spec-to-ir` row covers
//!   (the route fallback returning nothing): the in-memory, the binary and
//!   the changed-IR tests all fail (`uses`, `cluster`, `expects.*` are not
//!   lifted, and the untouched IR already differs from its note);
//! - `invariants/structure.rs` comparing nothing against the noted lift (the
//!   digest comparison taken out): `an_ir_changed_and_not_its_spec_is_refused`
//!   fails;
//! - the IR-only-rewrite half asserts slice S3's rule (its own mutation is
//!   measured in `an_ir_only_rewrite_is_refused`); not re-run here, since S3
//!   owns the file.

mod pact_ir_support;
mod serving_support;

use std::collections::BTreeMap;

use pact_ir::invariants::structure;
use pact_ir::invariants::structure::SPEC_ATTR;
use pact_ir::ir::A_LIFT_THAT_IS_NOT_THE_SPEC;
use serde_json::Value;
use serving_support::{assert_refused, check, compile, copy_tree, example, fresh, ir};

#[test]
fn every_worked_deployment_and_fixture_lifts_back_row_for_row() {
    for root in [example(), pact_ir_support::ir_tree(fresh, copy_tree)] {
        let c = pact_ir_support::checked(&root);
        let built = pact_ir_support::every(&c);
        assert!(built.len() >= 18, "every deployment and package fixture: {}", built.len());
        assert!(built.iter().filter(|b| b.fixture).count() >= 8, "the package fixtures are lifted too");
        for b in &built {
            let back = structure::lifts_back(&b.ir, &b.rd);
            assert!(back.is_empty(), "{} (fixture: {}) does not lift back:\n{back:#?}", b.name, b.fixture);
            let (rows, clash) = structure::lift(&b.ir);
            assert!(clash.is_empty(), "{}: {clash:#?}", b.name);
            assert!(!rows.is_empty(), "{}: the IR holds the spec", b.name);
        }
    }
}

/// The rows the printed IR holds, `path → value`.
fn held(ir_json: &Value) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for part in ["nodes", "hyperedges"] {
        for n in ir_json[part].as_array().unwrap() {
            if let Some(Value::Object(rows)) = n["attrs"].get(SPEC_ATTR) {
                for (k, v) in rows {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out
}

#[test]
fn what_pact_ir_prints_lifts_back_to_what_pact_compile_prints() {
    let mut n = 0;
    let mut dirs: Vec<_> = std::fs::read_dir(example().join("deployments")).unwrap().flatten().map(|e| e.path()).collect();
    dirs.sort();
    for d in dirs {
        let compiled = compile(&d);
        assert!(compiled.ok(), "{}", compiled.stderr);
        let fields: BTreeMap<String, Value> = compiled.json()["fields"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["origin"] != "absent-means")
            .map(|f| (f["path"].as_str().unwrap().to_string(), f["value"].clone()))
            .collect();
        let printed = ir(&d, &["--json"]);
        assert!(printed.ok(), "{}: {}", d.display(), printed.stderr);
        assert_eq!(held(&printed.json()), fields, "{}", d.display());
        n += 1;
    }
    assert!(n >= 10, "every deployment of the worked catalogue: {n}");
}

#[test]
fn an_ir_changed_and_not_its_spec_is_refused() {
    let c = pact_ir_support::checked(&example());
    let b = pact_ir_support::one(&c, "chat-b-pd");
    assert!(structure::check(&b.ir).is_empty());

    // A value moved on one holder, as an IR-only rewrite would move it.
    let mut moved = b.ir.clone();
    let unit = moved.nodes.iter_mut().find(|n| n.id == "chat-b-pd#pool/readers/unit").unwrap();
    unit.attrs.get_mut(SPEC_ATTR).unwrap()["pools.readers.unit.parallel.tp"] = Value::from(4);
    let said = structure::check(&moved);
    assert_eq!(said.iter().filter(|r| r.rule == A_LIFT_THAT_IS_NOT_THE_SPEC).count(), 1, "{said:#?}");
    assert_eq!(structure::lifts_back(&moved, &b.rd).len(), 1, "one path differs");

    // A holder taken out: its rows are no longer in the lift.
    let mut lost = b.ir.clone();
    lost.hyperedges.retain(|h| h.id != "chat-b-pd#hand-off/kv");
    assert!(structure::check(&lost).iter().any(|r| r.rule == A_LIFT_THAT_IS_NOT_THE_SPEC));
    assert!(structure::lifts_back(&lost, &b.rd).iter().any(|r| r.path.as_deref() == Some("hand-offs.kv.how")));

    // Two holders of one row that disagree.
    let mut split = b.ir.clone();
    let route = split.nodes.iter_mut().find(|n| n.id == "chat-b-pd#route").unwrap();
    route.attrs.get_mut(SPEC_ATTR).unwrap()["pools.readers.engine"] = Value::String("another-engine".into());
    assert!(structure::lift(&split).1.iter().any(|r| r.path.as_deref() == Some("pools.readers.engine")));
}

#[test]
fn an_ir_only_rewrite_never_reaches_the_ir() {
    let dst = fresh("ir-only-rewrite");
    copy_tree(&example(), &dst);
    std::fs::create_dir_all(dst.join("rewrites")).unwrap();
    std::fs::write(
        dst.join("rewrites/graph-only.yaml"),
        "description: Change the graph and not the spec.\n\
         matches: {node: flow.ask, kind: decode, pool-has: {model.routed-experts: present}}\n\
         binds: {pool: matched.pool}\n\
         applies-when:\n  - {fact: model.routed-experts, more-than: \"8\"}\n\
         produces: {into: deployment, patch: {}}\n",
    )
    .unwrap();
    assert_refused(&check(&dst), "serving/an-ir-only-rewrite");
}
