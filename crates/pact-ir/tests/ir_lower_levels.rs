//! The IR's L2–L4, R and O are the resolved deployment in one vocabulary
//! (docs/102 §7.1, §7.2, §7.6; plan §4.1, slice S1): every deployment and
//! package fixture of the worked catalogue builds an IR with no refusal,
//! every written row of its fields table has a holder, the lowerings go
//! L2 → L3 → L4, and the worked prefill/decode split has the nodes and
//! hyperedges docs/102 §7.2 draws.

mod support;

use pact_ir::build::{Inputs, build};
use pact_ir::invariants::structure;
use pact_ir::invariants::structure::SPEC_ATTR;
use pact_ir::ir::{Control, EdgeKind, Interface, Ir, Level};
use pact_loader::serving::resolve;
use serde_json::Value;

/// Every deployment and package fixture of the worked catalogue, built.
fn every() -> Vec<(String, bool, Ir, pact_loader::serving::resolved::ResolvedDeployment)> {
    let c = support::example();
    let cat = c.catalogue();
    let mut out = Vec::new();
    for m in resolve::merged(&cat) {
        let Ok(rd) = pact_loader::serving::resolved::resolve(&cat, &m, None) else {
            continue;
        };
        let ir = build(&Inputs::new(c.catalogue(), &rd));
        out.push((m.name.clone(), m.is_fixture, ir, rd));
    }
    out
}

/// Mutation, measured (in `build/lower.rs`, restored after): holding a row
/// on no node when no row of the table covers it (the route fallback
/// returning nothing) fails this test and the next.
#[test]
fn every_worked_deployment_builds_with_no_refusal_and_lifts_back() {
    let all = every();
    assert!(all.len() >= 18, "every deployment and package fixture: {}", all.len());
    for (name, fixture, ir, rd) in &all {
        assert!(ir.refusals.is_empty(), "{name} (fixture: {fixture}): {:#?}", ir.refusals);
        let back = structure::lifts_back(ir, rd);
        assert!(back.is_empty(), "{name} (fixture: {fixture}) does not lift back: {:#?}", back);
    }
}

fn chat_b() -> Ir {
    let c = support::example();
    support::ir(&c, "chat-b-pd")
}

fn edge<'a>(ir: &'a Ir, id: &str) -> &'a pact_ir::ir::Hyperedge {
    ir.hyperedge(id).unwrap_or_else(|| panic!("no hyperedge {id}: {:?}", ir.hyperedges.iter().map(|h| &h.id).collect::<Vec<_>>()))
}

/// Mutations, measured (in `build/lower.rs`, restored after): dropping the
/// ports from a work node, making the pool-to-unit lowering `approximate`,
/// or taking the route's op from the table only (no schema fallback: no L2
/// route node, and nothing to hold the rows no row covers) each fail this
/// test; the last fails the one above too.
#[test]
fn the_prefill_decode_split_is_the_graph_docs_102_draws() {
    let ir = chat_b();
    let node = |id: &str| ir.node(id).unwrap_or_else(|| panic!("no node {id}"));
    let route = node("chat-b-pd#route");
    assert_eq!(route.level, Level::L2);
    let read = node("chat-b-pd#work/read-prompt");
    assert_eq!((read.level, read.op.as_str(), read.kind.as_deref()), (Level::L3, "flow.ask", Some("prefill")));
    assert_eq!(read.answers.as_deref(), Some("exact-up-to-numerics"));
    let kv = read.ports.iter().find(|p| p.payload == "kv").expect("an out port of kv");
    assert!(kv.fingerprint.as_deref().is_some_and(|f| f.starts_with("sha256:")));
    assert!(read.interfaces.contains(&Interface::HasPorts));
    let pool = node("chat-b-pd#pool/readers");
    assert_eq!((pool.level, pool.op.as_str()), (Level::L3, "actor.pool"));
    assert_eq!(pool.attrs["engine"], Value::String("token-engine-b".into()));
    let unit = node("chat-b-pd#pool/readers/unit");
    assert_eq!((unit.level, unit.op.as_str()), (Level::L4, "actor.unit"));
    assert_eq!(unit.attrs["parallel"]["tp"], Value::from(2));
    let keep = node("chat-b-pd#keep/conversations");
    assert_eq!((keep.level, keep.op.as_str()), (Level::L3, "store.write"));
    assert_eq!(node("chat-b-pd#keep/conversations/tier/host").op, "store.tier");
    assert_eq!(node("chat-b-pd#route/chooser/prefix-hit").op, "flow.choose");
    assert_eq!(node("chat-b-pd#route/admission").op, "flow.await");
    assert!(ir.at_level(Level::R).iter().any(|n| n.id == "chat-b-pd#cluster/site-a/class/gpu-80g"));

    // Hyperedges.
    let step = edge(&ir, "chat-b-pd#route/then/read-prompt->write-answer");
    assert_eq!((step.kind, step.control), (EdgeKind::Control, Some(Control::Sequence)));
    assert_eq!(step.cadence.as_deref(), Some("request"));
    let cut = edge(&ir, "chat-b-pd#edge/cut/pool.readers->pool.writers/kv");
    assert_eq!((cut.kind, cut.family.as_deref()), (EdgeKind::Dataflow, Some("cut")));
    assert_eq!(cut.attrs["completion"]["written"], Value::String("chat-b-pd#hand-off/kv".into()));
    assert_eq!(cut.pins["producers"], vec!["chat-b-pd#work/read-prompt".to_string()]);
    assert_eq!(edge(&ir, "chat-b-pd#hand-off/kv").kind, EdgeKind::Dataflow);
    assert_eq!(edge(&ir, "chat-b-pd#pool/readers/unit/collective/tp").kind, EdgeKind::Collective);
    let placed = edge(&ir, "chat-b-pd#pool/readers/assign/gpu-80g");
    assert_eq!(placed.kind, EdgeKind::WithinDomain);
    assert_eq!(placed.pins["on"], vec!["chat-b-pd#cluster/site-a/class/gpu-80g".to_string()]);
    let budget = edge(&ir, "chat-b-pd#promise/first-reply-within");
    assert_eq!(budget.kind, EdgeKind::Budget);
    assert_eq!(budget.attrs["statistic"], Value::String("p95".into()), "the statistic qualifies each promise");
    assert!(ir.hyperedge("chat-b-pd#promise/statistic").is_none(), "the statistic is no promise of its own");

    // Lowerings.
    let down = ir.realised_by("chat-b-pd#route");
    assert_eq!(down.len(), 1);
    assert_eq!(down[0].to, vec!["chat-b-pd#work/read-prompt".to_string(), "chat-b-pd#work/write-answer".to_string()]);
    let unit_low = ir.realised_by("chat-b-pd#pool/readers");
    assert_eq!(unit_low[0].to, vec!["chat-b-pd#pool/readers/unit".to_string()]);
    assert_eq!(unit_low[0].obligation, pact_ir::ir::Obligation::Exact);

    // The fields table, held: a setting on the unit, a hand-off on its edge,
    // a deployment-wide row on the route.
    let held = |id: &str, path: &str| {
        let a = ir.node(id).map(|n| &n.attrs).or_else(|| ir.hyperedge(id).map(|h| &h.attrs)).unwrap();
        a.get(SPEC_ATTR).and_then(|s| s.get(path)).cloned()
    };
    assert_eq!(held("chat-b-pd#hand-off/kv", "hand-offs.kv.how"), Some(Value::String("pull".into())));
    assert_eq!(held("chat-b-pd#route", "cluster"), Some(Value::String("site-a".into())));
    assert_eq!(held("chat-b-pd#pool/readers", "replicas.pools.readers.at-most"), Some(Value::from(8)));
    assert_eq!(held("chat-b-pd#pool/readers/unit", "pools.readers.unit.parallel.tp"), Some(Value::from(2)));
    assert_eq!(
        ir.node("chat-b-pd#pool/readers").unwrap().attrs["replicas"]["at-most"]["bound-at"],
        Value::String("live".into()),
        "an attribute row keeps when its value is bound"
    );
}
