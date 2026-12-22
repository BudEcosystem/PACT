//! `pact_ir::rewrite::differences`: two IRs compared as graphs, modulo their
//! deployments' names — what a rewrite's fixture check holds the patched
//! `before` and the `after` to (plan §4.3).

use pact_ir::ir::{EdgeKind, Ir, Level};
use pact_ir::rewrite::differences;
use pact_ir::testing::IrBuilder;
use serde_json::json;

fn graph(d: &str, ep: i64) -> Ir {
    let w = format!("{d}#work/write-answer");
    let p = format!("{d}#pool/writers");
    IrBuilder::new(d)
        .node(&w, Level::L3, "flow.ask")
        .kind(&w, "decode")
        .node(&p, Level::L3, "actor.pool")
        .attr(&p, "unit.parallel", json!({"ep": ep}))
        .attr(&p, "runs", json!([w.clone()]))
        .edge(&format!("{d}#edge/runs"), EdgeKind::WithinDomain, &[("members", &[p.as_str(), w.as_str()])])
        .build()
}

/// The same graph under two names is the same; a node that differs, or one
/// more of a node, is a difference, named on the side that holds it.
///
/// Mutation, measured: comparing node sets rather than multisets misses the
/// duplicated node and fails the last assertion; not writing the
/// deployment's name as `<d>` in what is compared (ids inside attributes and
/// pins) fails the first.
#[test]
fn two_irs_are_compared_as_graphs_modulo_their_names() {
    assert_eq!(differences(&graph("before", 8), &graph("after", 8)), Vec::<String>::new());
    let d = differences(&graph("before", 8), &graph("after", 16));
    assert_eq!(d.len(), 2, "{d:#?}");
    assert!(d[0].starts_with("'before' holds '<d>#pool/writers'"), "{d:#?}");
    assert!(d[1].starts_with("'after' holds '<d>#pool/writers'"), "{d:#?}");
    let mut twice = graph("after", 8);
    let mut extra = twice.nodes[0].clone();
    extra.id = format!("{}-again", extra.id);
    twice.nodes.push(extra);
    assert_eq!(differences(&graph("before", 8), &twice).len(), 1);
}
