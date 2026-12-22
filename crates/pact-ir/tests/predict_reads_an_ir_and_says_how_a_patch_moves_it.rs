//! `predict::predict` reads an IR — its deployment as the catalogue holds
//! it, with what the IR's pool and unit nodes say laid over it — and
//! `predict::delta(before, after)` says, term by term and model by model,
//! how a patch moves each prediction (for `pact propose`, S4). Unit tests
//! with `pact_ir::testing::IrBuilder` over `tests/trees/serving-plan`'s
//! `chat-x-a`.
//!
//! Mutations, measured: ignoring the unit node's `parallel.tp` attribute
//! fails `an_irs_layout_is_read_from_its_nodes`; a delta of `before - after`
//! fails `a_delta_is_after_less_before` (its sign); a delta that keeps a
//! side's value where the other is unknown fails it too.

mod support;

use pact_ir::ir::{self, Level};
use pact_ir::optimise::Term;
use pact_ir::predict::{delta, predict};
use pact_ir::testing::IrBuilder;
use serde_json::json;
use support::*;

fn plan_tree() -> pact_loader::serving::Checked {
    checked(&utf8(repo().join("tests/trees/serving-plan")))
}

fn ir_with_tp(tp: Option<i64>) -> pact_ir::ir::Ir {
    let pool_op = ir::spec_row("pools.p").and_then(|r| r.op).unwrap();
    let unit_op = ir::spec_row("pools.p.unit").and_then(|r| r.op).unwrap();
    let mut b = IrBuilder::new("chat-x-a")
        .node("chat-x-a#pool/together", Level::L3, &pool_op)
        .node("chat-x-a#pool/together/unit", Level::L4, &unit_op);
    if let Some(tp) = tp {
        b = b.attr("chat-x-a#pool/together/unit", "parallel", json!({"tp": tp}));
    }
    b.build()
}

fn per_word_floor(ps: &[pact_ir::optimise::Prediction]) -> Option<f64> {
    ps.iter().find(|p| p.model == "memory-bandwidth-bound@1").and_then(|p| p.low)
}

#[test]
fn an_irs_layout_is_read_from_its_nodes() {
    let c = plan_tree();
    let terms = [Term::Latency("per-word-under".to_string())];
    let as_written = predict(&c.catalogue(), &ir_with_tp(None), &terms);
    let split = predict(&c.catalogue(), &ir_with_tp(Some(2)), &terms);
    let one = per_word_floor(&as_written).expect("chat-x-a streams tokens and its class records a bandwidth");
    assert!((one - 28e9 / 3.35e12).abs() < 1e-12);
    assert!((per_word_floor(&split).unwrap() - one / 2.0).abs() < 1e-12, "{split:?}");
    // Every prediction names its model; chat-x-a's own measurement is never
    // copied as one taken elsewhere.
    assert!(as_written.iter().all(|p| p.model.contains('@')));
    assert!(as_written.iter().filter(|p| p.model == "measured-elsewhere@1").all(|p| p.low.is_none()));
}

#[test]
fn a_delta_is_after_less_before() {
    let c = plan_tree();
    let terms = [Term::Latency("per-word-under".to_string())];
    let d = delta(&ir_with_tp(None), &ir_with_tp(Some(2)), &c.catalogue(), &terms);
    let floor = d.iter().find(|p| p.model == "memory-bandwidth-bound@1").expect("a delta of the floor");
    let one = 28e9 / 3.35e12;
    assert!((floor.low.unwrap() - (one / 2.0 - one)).abs() < 1e-12, "{floor:?}");
    assert_eq!(floor.high, None, "the floor's high is unknown on both sides");
    let measured = d.iter().find(|p| p.model == "measured-elsewhere@1").expect("each model's delta");
    assert_eq!((measured.low, measured.high), (None, None));
    // Moved to a class site A has no record of: the floor after is unknown,
    // so the delta is too — never the side that is known.
    let pool_op = ir::spec_row("pools.p").and_then(|r| r.op).unwrap();
    let elsewhere = IrBuilder::new("chat-x-a")
        .node("chat-x-a#pool/together", Level::L3, &pool_op)
        .attr("chat-x-a#pool/together", "runs-on.devices", json!([{"class": "small-24g"}]))
        .build();
    let after = predict(&c.catalogue(), &elsewhere, &terms);
    assert_eq!(per_word_floor(&after), None, "{after:?}");
    let d = delta(&ir_with_tp(None), &elsewhere, &c.catalogue(), &terms);
    let floor = d.iter().find(|p| p.model == "memory-bandwidth-bound@1").unwrap();
    assert_eq!((floor.low, floor.high), (None, None), "{floor:?}");
    // An IR of a deployment the catalogue does not hold, with nothing on
    // its nodes, predicts nothing.
    let nowhere = IrBuilder::new("nowhere").build();
    assert!(predict(&c.catalogue(), &nowhere, &terms).is_empty());
}
