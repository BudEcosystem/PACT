//! **V17–V19 hold on every fixture, and each violation is found** (docs/102
//! §7.4; plan §4.1; slice S1).
//!
//! - V17: no `control` or `dataflow` hyperedge joins two pools at a cadence
//!   that stays inside one unit (finer than a streamed `chunk`, as the
//!   checker reads docs/102 §4.3) — `ir/a-route-edge-finer-than-request-across-pools`;
//! - V18: every `may` edge that needs a completion has one —
//!   `ir/a-may-edge-with-no-completion`;
//! - V19: every producer's out port and consumer's in port on a dataflow
//!   edge meet, or an enforcer is pinned between — `ir/ports-that-do-not-meet`.
//!
//! The worked catalogue, every `tests/trees/serving-*` catalogue that is
//! whole, and `tests/trees/serving-ir` laid over the worked catalogue build
//! with none of the three; hand-built IRs that break each are refused, once,
//! at the hyperedge.
//!
//! Mutations, measured (in `invariants/structure.rs`):
//! - V17 counting the pins' nodes and not their pools: a fine step inside
//!   one pool is refused (`a_fine_edge_inside_one_pool_stands`), and so are
//!   edges of the worked catalogue (`every_fixture_holds_v17_to_v19`);
//! - V17 refusing anything finer than `request` (a `chunk` too): the
//!   hand-built chunk case fails (the worked catalogue has no chunk edge
//!   across pools);
//! - V18 ignoring `needs-completion: false`: the outside-pool case fails;
//! - V19 comparing an attribute unknown on one end: the `unknown` case
//!   fails;
//! - V19 comparing fingerprints too (how this file was first written):
//!   moe-pd and `serving-answers`' split fail the every-fixture assertion —
//!   their kv ports carry two layouts' states and meet.

mod pact_ir_support;
mod serving_support;

use std::collections::BTreeMap;

use pact_ir::invariants::structure;
use pact_ir::ir::{
    A_MAY_EDGE_WITH_NO_COMPLETION, A_ROUTE_EDGE_FINER_THAN_REQUEST_ACROSS_POOLS, Control, Direction, EdgeKind, Hyperedge, Level,
    PORTS_THAT_DO_NOT_MEET, Port,
};
use pact_ir::testing::IrBuilder;
use serde_json::json;
use serving_support::{copy_tree, example, fresh, repo};

const V: [&str; 3] = [A_ROUTE_EDGE_FINER_THAN_REQUEST_ACROSS_POOLS, A_MAY_EDGE_WITH_NO_COMPLETION, PORTS_THAT_DO_NOT_MEET];

#[test]
fn every_fixture_holds_v17_to_v19() {
    let mut roots = vec![example(), pact_ir_support::ir_tree(fresh, copy_tree)];
    let mut trees: Vec<_> = std::fs::read_dir(repo().join("tests/trees"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("serving-")) && p.join("catalog.yaml").is_file())
        .collect();
    trees.sort();
    roots.extend(trees);
    let mut edges = 0;
    for root in roots {
        let schema = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
        let mut d = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(&schema, &mut d);
        let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
        let c = pact_loader::serving::checked(&camino::Utf8PathBuf::from_path_buf(root.clone()).unwrap(), &schema, &models);
        if c.diags.has_errors() {
            continue; // a tree that is a refusal's fixture
        }
        for b in pact_ir_support::every(&c) {
            let said: Vec<_> = [structure::v17(&b.ir), structure::v18(&b.ir), structure::v19(&b.ir)].concat();
            assert!(said.is_empty(), "{} in {}: {said:#?}", b.name, root.display());
            edges += b.ir.hyperedges.len();
        }
    }
    assert!(edges > 100, "{edges}");
}

fn two_pools() -> IrBuilder {
    IrBuilder::new("d")
        .node("d#pool/a", Level::L3, "actor.pool")
        .node("d#pool/b", Level::L3, "actor.pool")
        .node("d#work/x", Level::L3, "flow.ask")
        .attr("d#work/x", "pools", json!(["d#pool/a"]))
        .node("d#work/y", Level::L3, "flow.ask")
        .attr("d#work/y", "pools", json!(["d#pool/b"]))
}

fn rules(ir: &pact_ir::ir::Ir) -> Vec<&'static str> {
    structure::check(ir).into_iter().map(|r| r.rule).filter(|r| V.contains(r)).collect()
}

fn step(id: &str, from: &str, to: &str, cadence: &str) -> Hyperedge {
    let mut h = Hyperedge::new(id, EdgeKind::Control);
    h.control = Some(Control::Sequence);
    h.pins = BTreeMap::from([("from".to_string(), vec![from.to_string()]), ("to".to_string(), vec![to.to_string()])]);
    h.cadence = Some(cadence.to_string());
    h
}

#[test]
fn v17_a_step_finer_than_a_request_across_pools_is_refused() {
    let ir = two_pools().edge_with(step("s", "d#work/x", "d#work/y", "step")).build();
    assert_eq!(rules(&ir), vec![A_ROUTE_EDGE_FINER_THAN_REQUEST_ACROSS_POOLS]);
    assert_eq!(structure::v17(&ir)[0].path.as_deref(), Some("s"));
    let layer = two_pools().edge(
        "cut",
        EdgeKind::Dataflow,
        &[("src", &["d#pool/a"]), ("dst", &["d#pool/b"])],
    );
    let mut ir = layer.build();
    ir.hyperedges[0].cadence = Some("layer".into());
    assert_eq!(structure::v17(&ir).len(), 1, "a dataflow edge too");
    for fine in ["request", "turn", "chunk"] {
        let ir = two_pools().edge_with(step("s", "d#work/x", "d#work/y", fine)).build();
        assert!(rules(&ir).is_empty(), "{fine} may cross pools");
    }
}

#[test]
fn a_fine_edge_inside_one_pool_stands() {
    let ir = two_pools()
        .node("d#work/z", Level::L3, "flow.ask")
        .attr("d#work/z", "pools", json!(["d#pool/a"]))
        .edge_with(step("s", "d#work/x", "d#work/z", "step"))
        .build();
    assert!(rules(&ir).is_empty());
}

#[test]
fn v18_a_may_edge_with_no_completion_is_refused() {
    let base = || two_pools().edge("e", EdgeKind::Dataflow, &[("src", &["d#pool/a"]), ("dst", &["d#pool/b"])]).edge_attr("e", "strength", json!("may"));
    assert_eq!(rules(&base().build()), vec![A_MAY_EDGE_WITH_NO_COMPLETION]);
    assert!(rules(&base().edge_attr("e", "completion", json!({"written": "d#hand-off/h"})).build()).is_empty());
    assert!(rules(&base().edge_attr("e", "needs-completion", json!(false)).build()).is_empty(), "an end outside: nothing here carries it");
    let does = two_pools().edge("e", EdgeKind::Dataflow, &[("src", &["d#pool/a"])]).edge_attr("e", "strength", json!("does")).build();
    assert!(rules(&does).is_empty(), "V18 is about may-edges");
}

fn kv(direction: Direction, layout: &str, fingerprint: &str) -> Port {
    Port {
        name: format!("{}/kv", direction.word()),
        direction,
        payload: "kv".into(),
        cadence: Some("request".into()),
        attrs: BTreeMap::from([("layout".to_string(), layout.to_string())]),
        fingerprint: Some(fingerprint.into()),
    }
}

#[test]
fn v19_ports_that_do_not_meet_are_refused_unless_an_enforcer_is_between() {
    let cut = |out: Port, inp: Port| {
        two_pools()
            .port("d#work/x", out)
            .port("d#work/y", inp)
            .edge("e", EdgeKind::Dataflow, &[("src", &["d#pool/a"]), ("dst", &["d#pool/b"]), ("producers", &["d#work/x"]), ("consumers", &["d#work/y"])])
            .edge_attr("e", "payload", json!("kv"))
    };
    let meet = cut(kv(Direction::Out, "paged", "sha256:1"), kv(Direction::In, "paged", "sha256:1")).build();
    assert!(rules(&meet).is_empty());
    let apart = cut(kv(Direction::Out, "paged", "sha256:1"), kv(Direction::In, "flat", "sha256:2")).build();
    assert_eq!(rules(&apart), vec![PORTS_THAT_DO_NOT_MEET]);
    assert!(structure::v19(&apart)[0].message().contains("layout: paged against flat"));
    let states = cut(kv(Direction::Out, "paged", "sha256:1"), kv(Direction::In, "paged", "sha256:2")).build();
    assert!(rules(&states).is_empty(), "two layouts are two states, and their ports meet when their attributes do");
    let unknown = cut(kv(Direction::Out, "unknown", "sha256:1"), kv(Direction::In, "paged", "sha256:2")).build();
    assert!(rules(&unknown).is_empty(), "an attribute unknown on one end decides nothing");
    let enforced = cut(kv(Direction::Out, "paged", "sha256:1"), kv(Direction::In, "flat", "sha256:2"))
        .node("d#work/convert", Level::L3, "flow.ask")
        .port("d#work/convert", kv(Direction::In, "paged", "sha256:1"))
        .port("d#work/convert", kv(Direction::Out, "flat", "sha256:2"))
        .build();
    let mut enforced = enforced;
    enforced.hyperedges[0].pins.insert("enforcer".into(), vec!["d#work/convert".into()]);
    assert!(rules(&enforced).is_empty());
    // An enforcer must be a node that converts: one that is not in the IR,
    // or has no way in and out, enforces nothing.
    let mut ghost = enforced.clone();
    ghost.hyperedges[0].pins.insert("enforcer".into(), vec!["d#work/nothing".into()]);
    assert_eq!(rules(&ghost), vec![PORTS_THAT_DO_NOT_MEET]);
}

/// V19 refuses a pinned producer with no out port for the edge, and a
/// consumer with no in port, and compares the payloads of the ports it
/// finds. Mutation, measured: looking both ends up by the edge's payload and
/// skipping a pair with no port (the review's probe: producer with only
/// `out/tokens`, consumer with `in/kv`, an edge of `kv`) passes and fails
/// this.
#[test]
fn v19_a_missing_port_or_another_payload_is_refused() {
    let tokens = Port { name: "out/tokens".into(), direction: Direction::Out, payload: "tokens".into(), cadence: None, attrs: BTreeMap::new(), fingerprint: None };
    let edge = |b: IrBuilder| {
        b.edge("e", EdgeKind::Dataflow, &[("src", &["d#pool/a"]), ("dst", &["d#pool/b"]), ("producers", &["d#work/x"]), ("consumers", &["d#work/y"])])
            .edge_attr("e", "payload", json!("kv"))
            .build()
    };
    let other = edge(two_pools().port("d#work/x", tokens).port("d#work/y", kv(Direction::In, "paged", "sha256:1")));
    assert_eq!(rules(&other), vec![PORTS_THAT_DO_NOT_MEET], "an out port of another payload does not meet an in port of kv");
    assert!(structure::v19(&other)[0].message().contains("'tokens' against 'kv'"), "{}", structure::v19(&other)[0].message());
    let none = edge(two_pools().port("d#work/y", kv(Direction::In, "paged", "sha256:1")));
    assert_eq!(rules(&none), vec![PORTS_THAT_DO_NOT_MEET], "a producer with no port at all");
    assert!(structure::v19(&none)[0].message().contains("has no out port"), "{}", structure::v19(&none)[0].message());
}

/// Every IR built from a fixture refers only to what it holds, says why
/// each node nothing realises is a leaf, pins every hyperedge to something,
/// and — for a deployment that loads a model — can be read from each L0
/// agent whose call it serves down to L5 (the model as computed), through
/// L1, L2, L3 and L4. Mutation, measured: leaving out the work → unit
/// lowering (the review's blocker: works were leaves, pools roots) fails the
/// reachability assertion on `serving-ir-agent`.
#[test]
fn every_fixture_is_total_and_reads_from_an_agent_down_to_the_model() {
    let mut roots = vec![example(), pact_ir_support::ir_tree(fresh, copy_tree)];
    let mut trees: Vec<_> = std::fs::read_dir(repo().join("tests/trees"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("serving-")) && p.join("catalog.yaml").is_file())
        .collect();
    trees.sort();
    roots.extend(trees);
    let mut built = 0;
    for root in roots {
        let schema = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
        let mut d = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(&schema, &mut d);
        let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
        let c = pact_loader::serving::checked(&camino::Utf8PathBuf::from_path_buf(root.clone()).unwrap(), &schema, &models);
        if c.diags.has_errors() {
            continue;
        }
        for b in pact_ir_support::every(&c) {
            let said: Vec<_> = [structure::references(&b.ir), structure::totality(&b.ir), structure::pins(&b.ir)].concat();
            assert!(said.is_empty(), "{} in {}: {said:#?}", b.name, root.display());
            // Every work reaches the units that run it.
            for w in b.ir.nodes.iter().filter(|n| n.id.contains("#work/")) {
                if w.attrs.get("pools").and_then(|p| p.as_array()).is_some_and(|p| !p.is_empty()) {
                    assert!(!b.ir.realised_by(&w.id).is_empty(), "{} in {}: nothing realises {}", b.name, root.display(), w.id);
                }
            }
            built += 1;
        }
    }
    assert!(built > 20, "{built}");

    // From an agent to the model as computed, on the agent tree.
    let tree = repo().join("tests/trees/serving-ir-agent");
    let run = serving_support::ir(
        tree.join("deployments/tries-a"),
        &["--workspace", &tree.join("desk").to_string_lossy(), "--traces", &tree.join("desk-run.json").to_string_lossy(), "--json"],
    );
    let out = run.json();
    let level: BTreeMap<String, String> =
        out["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap().to_string(), n["level"].as_str().unwrap().to_string())).collect();
    let mut below: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in out["lowerings"].as_array().unwrap() {
        below.entry(l["from"].as_str().unwrap().to_string()).or_default().extend(l["to"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()));
    }
    let reach = |from: &str| {
        let mut seen = std::collections::BTreeSet::new();
        let mut todo = vec![from.to_string()];
        while let Some(x) = todo.pop() {
            for y in below.get(&x).cloned().unwrap_or_default() {
                if seen.insert(y.clone()) {
                    todo.push(y);
                }
            }
        }
        seen.into_iter().filter_map(|id| level.get(&id).cloned()).collect::<std::collections::BTreeSet<_>>()
    };
    let levels: Vec<String> = reach("desk@ws#agents.solver").into_iter().collect();
    assert_eq!(levels, ["L1", "L2", "L3", "L4", "L5"], "{}", out["lowerings"]);
}
