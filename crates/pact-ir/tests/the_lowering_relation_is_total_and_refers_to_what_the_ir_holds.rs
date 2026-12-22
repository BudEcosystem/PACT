//! The lowering relation refers only to what the IR holds, records exactly
//! the levels it skips, and is total down to L6: every node at L0–L5 is
//! realised by something or says why not (`leaf`). Every hyperedge pins a
//! node. (docs/102 §7.3; the review of phases 5–6.)
//!
//! Mutations, measured: dropping the `ir.node(..) else continue` → refusal
//! change (the review's probe: `d#route -> [d#work/ghost]` and
//! `d#nothing -> [d#route]` passed) fails the first test; comparing
//! `skipped` with nothing fails the second; not reading `leaf` (or not
//! checking totality at all) fails the third.

use pact_ir::invariants::structure::{self, LEAF_ATTR};
use pact_ir::ir::{
    A_HYPEREDGE_THAT_PINS_NOTHING, A_LOWERING_OF_NOTHING, A_NODE_NOTHING_REALISES, A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN, EdgeKind, Level, Lowering,
    Obligation,
};
use pact_ir::testing::IrBuilder;
use serde_json::json;

fn op(path: &str) -> String {
    pact_ir::ir::spec_row(path).and_then(|r| r.op).unwrap()
}

fn rules(rs: Vec<pact_ir::Refusal>) -> Vec<&'static str> {
    rs.into_iter().map(|r| r.rule).collect()
}

#[test]
fn a_lowering_of_nothing_is_refused() {
    let ask = op("work.w");
    let ir = IrBuilder::new("d")
        .node("d#route", Level::L2, &ask)
        .node("d#work/w", Level::L3, &ask)
        .lower("ghost", "d#route", &["d#work/ghost"], Obligation::Exact)
        .lower("nothing", "d#nothing", &["d#route"], Obligation::Exact)
        .lower("fine", "d#route", &["d#work/w"], Obligation::Exact)
        .build();
    assert_eq!(rules(structure::references(&ir)), [A_LOWERING_OF_NOTHING, A_LOWERING_OF_NOTHING]);
    let empty = IrBuilder::new("d").node("d#route", Level::L2, &ask).lowering_with(Lowering::new("none", "d#route", Vec::new(), Obligation::Exact)).build();
    assert_eq!(rules(structure::references(&empty)), [A_LOWERING_OF_NOTHING]);
}

#[test]
fn a_lowering_records_exactly_the_levels_it_skips() {
    let ask = op("work.w");
    let base = || IrBuilder::new("d").node("ws@ws#a", Level::L0, "actor.model").node("d#work/w", Level::L3, &ask);
    let mut wrong = Lowering::new("l", "ws@ws#a", vec!["d#work/w".into()], Obligation::Approximate);
    wrong.skipped = vec![Level::L5];
    assert_eq!(rules(structure::references(&base().lowering_with(wrong).build())), [A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN]);
    let silent = Lowering::new("l", "ws@ws#a", vec!["d#work/w".into()], Obligation::Approximate);
    assert_eq!(rules(structure::references(&base().lowering_with(silent).build())), [A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN]);
    let mut right = Lowering::new("l", "ws@ws#a", vec!["d#work/w".into()], Obligation::Approximate);
    right.skipped = vec![Level::L1, Level::L2];
    assert!(structure::references(&base().lowering_with(right).build()).is_empty());
}

#[test]
fn a_node_nothing_realises_says_why_and_every_edge_pins_a_node() {
    let ask = op("work.w");
    let ir = IrBuilder::new("d")
        .node("d#route", Level::L2, &ask)
        .node("d#work/w", Level::L3, &ask)
        .node("d#work/v", Level::L3, &ask)
        .attr("d#work/v", LEAF_ATTR, json!("an operator pool's work: no model is below it"))
        .node("d#pool/p/model/m", Level::L5, "actor.model")
        .lower("l", "d#route", &["d#work/w", "d#work/v"], Obligation::Exact)
        .edge("e", EdgeKind::Budget, &[])
        .build();
    let said = structure::totality(&ir);
    assert_eq!(said.iter().map(|r| r.path.clone().unwrap_or_default()).collect::<Vec<_>>(), ["d#pool/p/model/m", "d#work/w"]);
    assert!(said.iter().all(|r| r.rule == A_NODE_NOTHING_REALISES));
    assert_eq!(rules(structure::pins(&ir)), [A_HYPEREDGE_THAT_PINS_NOTHING]);
}
