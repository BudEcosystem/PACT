//! **Hand-built IRs for unit tests** (plan §3.4, §9): S3, S4, S5 and S6 test
//! against an [`Ir`] before S1 and S2's builder lands.
//!
//! Owner: the foundation; shared after it (a change is a request). Not part
//! of the public API (`#[doc(hidden)]`).
//!
//! ```text
//! use pact_ir::ir::{Control, EdgeKind, Level, Obligation};
//! use pact_ir::testing::IrBuilder;
//! let ir = IrBuilder::new("chat-a")
//!     .node("chat-a#work/attempt", Level::L3, OP_ASK)          // the op as the test reads it from the table
//!     .kind("chat-a#work/attempt", "attempt")
//!     .attr("chat-a#work/attempt", "forks", serde_json::json!("yes"))
//!     .node("chat-a#pool/writers", Level::L3, OP_POOL)
//!     .control("e1", Control::Fork, &[("from", &["chat-a#work/attempt"]), ("to", &["chat-a#work/vote"])])
//!     .lower("l1", "ws@ws#loops.l.steps.attempt", &["chat-a#work/attempt"], Obligation::Approximate)
//!     .choice("c1", Level::L3, "chat-a#pool/writers", &["pd-split@2", "aggregated@1"], Some(0))
//!     .build();
//! ```
//!
//! Every node gets its level's status from `spec/serving-ir.yaml`, its op's
//! interfaces from `spec/kernel.yaml`, the namespace `agent` at L0/L1 and
//! `serving` elsewhere (a `plugin:<record>/<name>` op gets `plugin:<record>`).
//! [`IrBuilder::build`] signs every node and sorts, as the builder does.
//! A method naming a node, an edge or a lowering that was not added first
//! panics: a test that names nothing is a broken test.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::ir::{
    Alternative, Choice, Control, EdgeKind, Figure, Hyperedge, Ir, Key, Level, Lowering, Node, Obligation, Port, Reference, Status, interfaces_of,
    plugin_op,
};

/// The key a hand-built IR has unless told otherwise.
pub const TEST_SPEC: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// A node at `level` with `op`, its status, namespace and interfaces filled
/// as [`IrBuilder::node`] fills them.
pub fn node(id: &str, level: Level, op: &str) -> Node {
    let namespace = match plugin_op(op) {
        Some((record, _)) => format!("plugin:{record}"),
        None if matches!(level, Level::L0 | Level::L1) => "agent".to_string(),
        None => "serving".to_string(),
    };
    let status = level.status().unwrap_or(Status::Declared);
    let mut n = Node::new(id, level, namespace, op, status);
    n.interfaces = interfaces_of(op);
    n
}

/// Builds an [`Ir`] by hand.
#[derive(Debug, Clone)]
pub struct IrBuilder {
    ir: Ir,
}

impl IrBuilder {
    /// An empty IR of `deployment`, keyed by [`TEST_SPEC`] and no lock.
    pub fn new(deployment: &str) -> IrBuilder {
        IrBuilder { ir: Ir::new(deployment, Key { spec: TEST_SPEC.to_string(), lock: None, inputs: None }) }
    }

    /// Key it by `spec` and `lock`.
    pub fn key(mut self, spec: &str, lock: Option<&str>) -> IrBuilder {
        self.ir.key = Key { spec: spec.to_string(), lock: lock.map(str::to_string), inputs: None };
        self
    }

    /// Add a node ([`node`]).
    pub fn node(mut self, id: &str, level: Level, op: &str) -> IrBuilder {
        self.ir.nodes.push(node(id, level, op));
        self
    }

    /// Add a node built elsewhere, as it is.
    pub fn node_with(mut self, n: Node) -> IrBuilder {
        self.ir.nodes.push(n);
        self
    }

    fn node_mut(&mut self, id: &str) -> &mut Node {
        self.ir.nodes.iter_mut().find(|n| n.id == id).unwrap_or_else(|| panic!("IrBuilder: no node '{id}' was added"))
    }

    /// Set a node's kind.
    pub fn kind(mut self, id: &str, kind: &str) -> IrBuilder {
        self.node_mut(id).kind = Some(kind.to_string());
        self
    }

    /// Set one of a node's attributes.
    pub fn attr(mut self, id: &str, key: &str, value: Value) -> IrBuilder {
        self.node_mut(id).attrs.insert(key.to_string(), value);
        self
    }

    /// Set a node's answer class.
    pub fn answers(mut self, id: &str, answers: &str) -> IrBuilder {
        self.node_mut(id).answers = Some(answers.to_string());
        self
    }

    /// Add origin labels to a node's outputs.
    pub fn origin(mut self, id: &str, labels: &[&str]) -> IrBuilder {
        self.node_mut(id).origin.extend(labels.iter().map(|l| (*l).to_string()));
        self
    }

    /// Add a port to a node.
    pub fn port(mut self, id: &str, port: Port) -> IrBuilder {
        self.node_mut(id).ports.push(port);
        self
    }

    /// Give an L0 node its reference.
    pub fn reference(mut self, id: &str, workspace: &str, path: &str, digest: &str) -> IrBuilder {
        self.node_mut(id).provenance.reference =
            Some(Reference { workspace: workspace.to_string(), path: path.to_string(), digest: digest.to_string() });
        self
    }

    /// Set one figure of a node's demand vector: `compute`, `memory.<tier>`,
    /// `bandwidth.<class>`, `latency.<word>`, `money-per-hour` or `energy`.
    pub fn figure(mut self, id: &str, term: &str, figure: Figure) -> IrBuilder {
        let d = &mut self.node_mut(id).demand;
        match term.split_once('.') {
            Some(("memory", k)) => {
                d.memory.insert(k.to_string(), figure);
            }
            Some(("bandwidth", k)) => {
                d.bandwidth.insert(k.to_string(), figure);
            }
            Some(("latency", k)) => {
                d.latency.insert(k.to_string(), figure);
            }
            _ => match term {
                "compute" => d.compute = Some(figure),
                "money-per-hour" => d.money_per_hour = Some(figure),
                "energy" => d.energy = Some(figure),
                other => panic!("IrBuilder: '{other}' is no term of a demand vector"),
            },
        }
        self
    }

    /// Add a hyperedge of `kind` with `pins` (role → node ids).
    pub fn edge(mut self, id: &str, kind: EdgeKind, pins: &[(&str, &[&str])]) -> IrBuilder {
        let mut h = Hyperedge::new(id, kind);
        h.pins = pins_of(pins);
        self.ir.hyperedges.push(h);
        self
    }

    /// Add a `control` hyperedge with its control word.
    pub fn control(mut self, id: &str, control: Control, pins: &[(&str, &[&str])]) -> IrBuilder {
        let mut h = Hyperedge::new(id, EdgeKind::Control);
        h.control = Some(control);
        h.pins = pins_of(pins);
        self.ir.hyperedges.push(h);
        self
    }

    /// Add a hyperedge built elsewhere, as it is.
    pub fn edge_with(mut self, h: Hyperedge) -> IrBuilder {
        self.ir.hyperedges.push(h);
        self
    }

    /// Set one of a hyperedge's attributes.
    pub fn edge_attr(mut self, id: &str, key: &str, value: Value) -> IrBuilder {
        let h = self.ir.hyperedges.iter_mut().find(|h| h.id == id).unwrap_or_else(|| panic!("IrBuilder: no hyperedge '{id}' was added"));
        h.attrs.insert(key.to_string(), value);
        self
    }

    /// Add a lowering: `from` realised by `to`.
    pub fn lower(mut self, id: &str, from: &str, to: &[&str], obligation: Obligation) -> IrBuilder {
        self.ir.lowerings.push(Lowering::new(id, from, to.iter().map(|t| (*t).to_string()).collect(), obligation));
        self
    }

    /// Add a lowering built elsewhere, as it is.
    pub fn lowering_with(mut self, l: Lowering) -> IrBuilder {
        self.ir.lowerings.push(l);
        self
    }

    /// Set a lowering's meters (ceiling word → meter) and origin map.
    pub fn conserves(mut self, id: &str, meters: &[(&str, &str)], origin: &[(&str, &str)]) -> IrBuilder {
        let l = self.ir.lowerings.iter_mut().find(|l| l.id == id).unwrap_or_else(|| panic!("IrBuilder: no lowering '{id}' was added"));
        l.meters = meters.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
        l.origin = origin.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
        self
    }

    /// Set the nodes whose outputs are a lowering's answer (V14).
    pub fn answered_by(mut self, id: &str, nodes: &[&str]) -> IrBuilder {
        let l = self.ir.lowerings.iter_mut().find(|l| l.id == id).unwrap_or_else(|| panic!("IrBuilder: no lowering '{id}' was added"));
        l.answered_by = nodes.iter().map(|n| (*n).to_string()).collect();
        self
    }

    /// Add a choice at `at` over `values`, every one legal, `chosen` the
    /// index chosen.
    pub fn choice(mut self, id: &str, level: Level, at: &str, values: &[&str], chosen: Option<usize>) -> IrBuilder {
        let alternatives = values
            .iter()
            .enumerate()
            .map(|(index, v)| Alternative { index, value: (*v).to_string(), lowering: None, legal: true, why: None })
            .collect();
        self.ir.choices.push(Choice { id: id.to_string(), level, at: at.to_string(), decided: None, alternatives, chosen });
        self
    }

    /// Add a choice built elsewhere, as it is.
    pub fn choice_with(mut self, c: Choice) -> IrBuilder {
        self.ir.choices.push(c);
        self
    }

    /// Add a note.
    pub fn note(mut self, note: &str) -> IrBuilder {
        self.ir.notes.push(note.to_string());
        self
    }

    /// The IR, every node signed, everything sorted. No invariant is run:
    /// call [`crate::invariants::check`] to see what it refuses.
    pub fn build(mut self) -> Ir {
        self.ir.sign();
        self.ir.sort();
        self.ir
    }
}

fn pins_of(pins: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
    pins.iter().map(|(role, ids)| ((*role).to_string(), ids.iter().map(|i| (*i).to_string()).collect())).collect()
}
