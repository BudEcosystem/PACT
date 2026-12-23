//! The foundation's contracts for phases 5-6 hold before any slice lands
//! (plan §3.3, §3.4, §3.9): `spec/serving-ir.yaml` reads into its typed rows,
//! every op it names is a row of `spec/kernel.yaml`, the IR's JSON and digest
//! are deterministic and cover what they say, a consumer admits only what it
//! reads, and the builder (all stubs but its frame) builds a keyed, thin,
//! well-formed IR of a worked deployment through the test support.
//!
//! Owner: the foundation. Slices do not edit it; integration may loosen an
//! assertion that a slice's body makes untrue (a thin IR stops being thin).

mod support;

use std::collections::BTreeSet;

use pact_ir::build::{Inputs, build};
use pact_ir::ir::{
    self, AN_IR_THIS_CONSUMER_DOES_NOT_READ, Control, EdgeKind, Figure, FigureProvenance, IR_VERSION, Interface, Level, Obligation, Reads, Status,
};
use pact_ir::testing::IrBuilder;

/// The kernel's op names, the test's own way: the keys under `ops:`.
fn kernel_rows() -> BTreeSet<String> {
    let text = std::fs::read_to_string(support::repo().join("spec/kernel.yaml")).unwrap();
    let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new("spec/kernel.yaml")).unwrap();
    doc.get("ops").and_then(pact_doc::Node::as_map).unwrap().keys().cloned().collect()
}

/// Mutation, measured: a level row with a status word this build does not
/// know (`status: seen`) drops out of `levels()` and fails the count; a
/// `spec-to-ir` row naming `flow.asks` fails the op assertion; `at-most:
/// soon` fails the back-off assertion.
#[test]
fn the_ir_table_reads_into_its_rows() {
    let levels = ir::levels();
    assert_eq!(levels.iter().map(|r| r.level).collect::<Vec<_>>(), Level::ALL.to_vec(), "one row per level, in order");
    let status = |l: Level| l.status();
    assert_eq!(status(Level::L0), Some(Status::Referenced));
    assert_eq!(status(Level::L1), Some(Status::Derived));
    assert_eq!(status(Level::L4), Some(Status::Constrained));
    assert_eq!(status(Level::L6), Some(Status::Observed));
    assert_eq!(status(Level::R), Some(Status::Probed));

    let rows = kernel_rows();
    let spec = ir::spec_to_ir();
    assert!(spec.len() >= 20, "{spec:?}");
    for r in &spec {
        let kinds = [r.op.is_some(), r.edge.is_some(), r.attr.is_some(), r.choice].iter().filter(|b| **b).count();
        assert_eq!(kinds, 1, "{r:?} says exactly one of op, edge, attr, choice");
        assert_eq!(r.op.is_some(), r.level.is_some(), "{r:?}: a node row has a level, no other row has one");
        assert_eq!(r.attr.is_some(), r.of.is_some(), "{r:?}: an attribute row says whose it is");
        if let Some(of) = &r.of {
            assert!(spec.iter().any(|n| &n.spec == of && n.op.is_some()), "{r:?}: `of` is a node row");
        }
        assert_eq!(r.control.is_some(), r.edge == Some(EdgeKind::Control), "{r:?}: a control edge names its word");
        if let Some(op) = &r.op {
            assert!(rows.contains(op), "{op} is a row of spec/kernel.yaml");
        }
    }
    let agent = ir::agent_ops();
    assert_eq!(agent.len(), 10);
    for a in &agent {
        assert!(a.op.as_ref().is_none_or(|op| rows.contains(op)), "{a:?}");
        assert!(a.op.is_some() || (a.edge == Some(EdgeKind::Control) && a.control.is_some()), "{a:?}");
    }
    assert!(agent.iter().any(|a| a.element == "together" && a.control == Some(Control::Fork)));

    assert_eq!(ir::namespaces().into_iter().collect::<Vec<_>>(), vec![("agent".to_string(), 1), ("serving".to_string(), 1)]);
    assert_eq!(ir::ceilings().len(), 5);
    assert_eq!(ir::ceilings().get("steps-at-most").map(String::as_str), Some("attempts"));
    let targets = ir::proposal_targets();
    assert_eq!(targets.len(), 4);
    let levels_covered: BTreeSet<Level> = targets.iter().flat_map(|t| t.levels.clone()).collect();
    assert_eq!(levels_covered.len(), 7, "every level L0-L6 has one target row");
    assert!(targets.iter().all(|t| !t.into.is_empty() && ["agent-owner", "field-owner", "platform-team"].contains(&t.merged_by.as_str())));
    assert!(targets.iter().all(|t| ["no", "tuned-and-free"].contains(&t.auto_accept.as_str())));
    let b = ir::backoff().expect("the back-off reads");
    assert_eq!((b.first.as_secs(), b.factor, b.at_most.as_secs()), (3600, 2, 7 * 24 * 3600));
    assert_eq!(ir::worth_it_over_default(), Some(0.05));
    let p = ir::predictors();
    assert_eq!(p.iter().map(|r| r.model()).collect::<Vec<_>>(), vec!["measured-elsewhere@1", "memory-bandwidth-bound@1"]);
}

/// Every word of the op table's `ir-interfaces:` column reads, and the ops
/// the spec-to-ir table makes nodes of carry the column.
///
/// Mutation, measured: `ir-interfaces: [holds-state, placable]` on one row
/// fails the count comparison.
#[test]
fn every_interface_column_word_is_an_interface() {
    let text = std::fs::read_to_string(support::repo().join("spec/kernel.yaml")).unwrap();
    let written: usize = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("ir-interfaces:"))
        .map(|v| v.trim().trim_matches(|c| c == '[' || c == ']').split(',').filter(|w| !w.trim().is_empty()).count())
        .sum();
    let read: usize = ir::kernel_ops().values().map(Vec::len).sum();
    assert!(written > 0);
    assert_eq!(read, written, "every interface word written reads");
    for r in ir::spec_to_ir() {
        if let Some(op) = r.op {
            assert!(!ir::interfaces_of(&op).is_empty(), "{op} has interfaces");
        }
    }
    assert!(ir::interfaces_of("plugin:a/b").is_empty());
    assert!(ir::is_an_op("plugin:a/b") && !ir::is_an_op("plugin:/b") && !ir::is_an_op("no.such-op"));
    assert_eq!(Interface::from_word("has-ports"), Some(Interface::HasPorts));
}

/// Mutation, measured: making the shortest matching row win, or letting a
/// pattern longer than the path match it, each fails this test.
#[test]
fn a_spec_path_is_the_longest_row_that_covers_it() {
    let row = |p: &str| ir::spec_row(p).map(|r| r.spec);
    assert_eq!(row("work.read-prompt.kind").as_deref(), Some("work.*"));
    assert_eq!(row("pools.readers.unit.parallel.tp").as_deref(), Some("pools.*.unit"));
    assert_eq!(row("pools.readers.engine").as_deref(), Some("pools.*"));
    assert_eq!(row("route.then.a->b.together.width").as_deref(), Some("route.then.*.together"));
    assert_eq!(row("route.then.a->b.bills").as_deref(), Some("route.then.*"));
    assert_eq!(row("decided.uses.how").as_deref(), Some("decided.*"));
    assert_eq!(row("work"), None);
    assert_eq!(row("description"), None);
}

fn two_nodes(first: &str, second: &str) -> pact_ir::ir::Ir {
    let op = |l: Level| ir::spec_to_ir().into_iter().find(|r| r.level == Some(l)).and_then(|r| r.op).unwrap();
    IrBuilder::new("d")
        .node(first, Level::L3, &op(Level::L3))
        .node(second, Level::L4, &op(Level::L4))
        .lower("l1", "d#pool/p", &["d#pool/p/unit"], Obligation::Exact)
        .note("b")
        .note("a")
        .build()
}

/// Mutation, measured: not sorting nodes in `Ir::to_json` fails the order
/// assertion; leaving `kind` out of a node's content fails the
/// "covers a node's content" assertion.
#[test]
fn the_irs_json_and_digest_are_one_order_and_cover_the_content() {
    let a = two_nodes("d#pool/p", "d#pool/p/unit");
    let mut b = a.clone();
    b.nodes.reverse();
    b.notes.reverse();
    assert_eq!(a.to_json(), b.to_json(), "the same IR in another order prints the same");
    assert_eq!(a.digest(), b.digest());
    let j = a.to_json();
    assert_eq!(j["digest"].as_str(), Some(a.digest().as_str()));
    let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["versions", "key", "deployment", "digest", "nodes", "hyperedges", "lowerings", "choices", "refusals", "notes"]);
    assert_eq!(j["versions"]["ir"], IR_VERSION);
    assert_eq!(j["nodes"][0]["id"], "d#pool/p");
    assert!(j["nodes"][0]["sig"].as_str().is_some_and(|s| s.starts_with("sha256:")));

    let mut c = a.clone();
    c.nodes[0].kind = Some("other".to_string());
    assert_ne!(c.digest(), a.digest(), "the digest covers a node's content");
    let mut moved = a.clone();
    moved.nodes[0].provenance.spec = Some("deployment.yaml:9:1".to_string());
    moved.nodes[0].id = "d#pool/q".to_string();
    assert_eq!(moved.nodes[0].signature(), a.nodes[0].signature(), "a signature is content alone: not id, not provenance");
    assert_eq!(a.realised_by("d#pool/p").len(), 1);
    assert_eq!(a.realising("d#pool/p/unit").len(), 1);
    assert!(a.realising("d#pool/p").is_empty());
    assert_eq!(a.at_level(Level::L4).len(), 1);
}

/// Mutation, measured: `admit` returning nothing, comparing only namespace
/// names (not versions), or not reading the nodes' namespaces each fails
/// this test.
#[test]
fn the_ir_admits_only_what_a_consumer_reads() {
    let ir = two_nodes("d#pool/p", "d#pool/p/unit");
    assert!(ir::admit(&ir, &Reads::current("test")).is_empty(), "this build reads what it writes");

    let mut old = Reads::current("an old consumer");
    old.ir = IR_VERSION + 1;
    let r = ir::admit(&ir, &old);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].rule, AN_IR_THIS_CONSUMER_DOES_NOT_READ);

    let mut narrow = Reads::current("a narrow consumer");
    narrow.namespaces.remove("agent");
    assert_eq!(ir::admit(&ir, &narrow).len(), 1, "a namespace the IR states and the consumer does not read");

    let mut other = Reads::current("a consumer of another version");
    other.namespaces.insert("serving".to_string(), 2);
    assert_eq!(ir::admit(&ir, &other).len(), 1);

    let plugin = IrBuilder::new("d").node("d#pool/p/plugin", Level::L4, "plugin:engine-plugins/x/step").build();
    let r = ir::admit(&plugin, &Reads::current("test"));
    assert_eq!(r.iter().filter_map(|x| x.path.clone()).collect::<Vec<_>>(), vec!["plugin:engine-plugins".to_string()]);
}

/// The five provenances print their own fields.
#[test]
fn every_figure_names_its_provenance() {
    let f = Figure::new(
        Some(0.8),
        "s",
        FigureProvenance::Measured { source: "measurements/chat-a.yaml".into(), harness: "h".into(), sample_size: 12, statistic: Some("p95".into()) },
    );
    assert_eq!(f.to_json()["provenance"]["kind"], "measured");
    assert_eq!(f.to_json()["provenance"]["statistic"], "p95");
    assert_eq!(Figure::unknown("GiB", "no record says").to_json()["provenance"]["why"], "no record says");
    let p = FigureProvenance::Predicted { model: "memory-bandwidth-bound@1".into(), fidelity: "bound".into() };
    assert_eq!(p.kind().word(), "predicted");
}

/// The builder's frame on a worked deployment: keyed by the resolved
/// deployment's digest and the lock's, at this build's versions, refusing
/// nothing, the same bytes twice — and the test support renders and loads
/// what a slice's test needs.
///
/// Mutation, measured: keying by the lock's `deployment` digest (the
/// authored one) instead of the resolved one fails the key assertion.
#[test]
fn the_builder_builds_a_keyed_ir_of_a_worked_deployment() {
    let c = support::example();
    let (rd, lock) = support::compile(&c, "chat-a");
    let a = support::ir(&c, "chat-a");
    assert_eq!(a.deployment, "chat-a");
    assert_eq!(a.key.spec, pact_loader::serving::resolved::json::digest(&rd));
    assert_eq!(a.key.lock.as_deref(), Some(lock.digest.as_str()));
    assert!(a.key.artefact_name().starts_with("ir-") && a.key.artefact_name().ends_with(".json"));
    assert_eq!(a.versions, ir::Versions::current());
    assert!(a.refusals.is_empty(), "{:?}", a.refusals);
    assert_eq!(support::print(&a), support::print(&support::ir(&c, "chat-a")), "the same inputs build the same IR");

    let targets = support::targets(&c);
    assert!(!targets.is_empty());
    let set = support::render(&rd, &lock, &c, &[targets[0].as_str()]);
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    inputs.renders = Some(&set);
    let ws = support::workspace("examples/refund-desk");
    let demands = support::demands(&ws, "tests/trees/serving-demand/refund-desk-run.json", None);
    assert!(!demands.is_empty());
    inputs.workspace = Some(support::workspace_input("refund-desk", &ws, demands));
    let b = build(&inputs);
    assert_eq!(b.key.revision(), a.key.revision(), "the revision is the deployment's and the lock's, whatever else is given");
    assert_ne!(b.key, a.key, "one key names one IR: what else it was built from is in the key's inputs");
    assert_ne!(b.key.artefact_name(), a.key.artefact_name());
    assert_eq!(b.key, build(&inputs).key, "and the same inputs give the same key");
}
