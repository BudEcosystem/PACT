//! **One node and hyperedge vocabulary at every level** (docs/102 §7.2:
//! "one op table", the hyperedge kinds, identity; §7.1 statuses; plan §4.1,
//! slice S1).
//!
//! Over the IR of every deployment and package fixture of the worked
//! catalogue, and of `tests/trees/serving-ir` laid over it:
//!
//! - every node's op is a row of `spec/kernel.yaml`, or a plugin op
//!   `plugin:<record>/<name>` whose record is an installed engine plugin, in
//!   the namespace `plugin:<record>` (every other node is `serving` at L2–L4
//!   and R, or `agent` at L0–L1), and the IR states every namespace its nodes
//!   use;
//! - every hyperedge kind is a word of the `hyperedge-kinds` kernel, every
//!   control word one of `controls`, and every node's level one of
//!   `ir-levels`, read from `spec/kernel.yaml` by this test;
//! - every node's status is its level's in `spec/serving-ir.yaml` `levels:`;
//! - every node's interfaces are its op's `ir-interfaces:` column;
//! - ids are unique, every pin and every lowering end names a node of the
//!   IR, and the L2, L3, L4 and R levels all hold nodes.
//!
//! Mutations, measured:
//! - `build/lower.rs` giving every node the namespace `serving` (a plugin op
//!   in it): the namespace assertion fails on `ir-plugin`;
//! - `build/lower.rs` giving every node `Status::Declared` in place of its
//!   level's (`level.status()`): the status assertion fails;
//! - a collective hyperedge pinning a member id that was never added (the
//!   unit's id written `<pool>/units`): the pin assertion fails.

mod pact_ir_support;
mod serving_support;

use std::collections::{BTreeMap, BTreeSet};

use pact_doc::Node;
use pact_ir::ir::{Level, plugin_op};
use serving_support::{copy_tree, example, fresh, repo};

fn kernel() -> Node {
    let text = std::fs::read_to_string(repo().join("spec/kernel.yaml")).unwrap();
    pact_doc::parse_yaml(&text, camino::Utf8Path::new("spec/kernel.yaml")).unwrap()
}

/// A kernel's words, members and proposed.
fn words(kernel: &Node, name: &str) -> BTreeSet<String> {
    let k = kernel.get("kernels").and_then(|k| k.get(name)).unwrap_or_else(|| panic!("no kernel {name}")).to_json();
    let mut out: BTreeSet<String> = k["members"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    out.extend(k["proposed"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)));
    out
}

/// `spec/serving-ir.yaml` `levels:`, level → status, read here.
fn statuses() -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(repo().join("spec/serving-ir.yaml")).unwrap();
    let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new("spec/serving-ir.yaml")).unwrap().to_json();
    doc["levels"].as_array().unwrap().iter().map(|r| (r["level"].as_str().unwrap().to_string(), r["status"].as_str().unwrap().to_string())).collect()
}

#[test]
fn every_node_and_edge_is_a_word_of_the_one_vocabulary() {
    let k = kernel();
    let ops = k.get("ops").and_then(Node::as_map).unwrap();
    let interfaces = |op: &str| -> BTreeSet<String> {
        ops.get(op)
            .and_then(|r| r.node.get("ir-interfaces"))
            .map(|v| v.to_json().as_array().cloned().unwrap_or_default().iter().filter_map(|w| w.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    let (kinds, controls, levels) = (words(&k, "hyperedge-kinds"), words(&k, "controls"), words(&k, "ir-levels"));
    let status = statuses();
    let mut seen_levels: BTreeSet<Level> = BTreeSet::new();
    let mut plugin_seen = false;
    for root in [example(), pact_ir_support::ir_tree(fresh, copy_tree)] {
        let c = pact_ir_support::checked(&root);
        let plugins: BTreeSet<String> = c.catalogue().subject("engine-plugins").map(|m| m.keys().cloned().collect()).unwrap_or_default();
        for b in pact_ir_support::every(&c) {
            let ir = &b.ir;
            let at = format!("{} (fixture: {})", b.name, b.fixture);
            let ids: BTreeSet<&str> = ir.nodes.iter().map(|n| n.id.as_str()).collect();
            assert_eq!(ids.len(), ir.nodes.len(), "{at}: node ids are unique");
            for n in &ir.nodes {
                seen_levels.insert(n.level);
                assert!(levels.contains(n.level.word()), "{at}: {} is at {}", n.id, n.level.word());
                assert_eq!(status.get(n.level.word()).map(String::as_str), Some(n.status.word()), "{at}: {}'s status", n.id);
                match plugin_op(&n.op) {
                    Some((record, _)) => {
                        plugin_seen = true;
                        assert!(plugins.contains(record), "{at}: {} names the plugin '{record}', which is not installed", n.id);
                        assert_eq!(n.namespace, format!("plugin:{record}"), "{at}: {}", n.id);
                        assert!(n.interfaces.is_empty(), "{at}: a plugin op has no interface column");
                    }
                    None => {
                        assert!(ops.contains_key(&n.op), "{at}: {} is `{}`, no row of spec/kernel.yaml", n.id, n.op);
                        let ns = if matches!(n.level, Level::L0 | Level::L1) { "agent" } else { "serving" };
                        assert_eq!(n.namespace, ns, "{at}: {}", n.id);
                        let mine: BTreeSet<String> = n.interfaces.iter().map(|i| i.word().to_string()).collect();
                        assert_eq!(mine, interfaces(&n.op), "{at}: {}'s interfaces are its op's column", n.id);
                    }
                }
                assert!(ir.versions.namespaces.contains_key(&n.namespace), "{at}: the IR states the namespace {}", n.namespace);
            }
            let edge_ids: BTreeSet<&str> = ir.hyperedges.iter().map(|h| h.id.as_str()).collect();
            assert_eq!(edge_ids.len(), ir.hyperedges.len(), "{at}: hyperedge ids are unique");
            for h in &ir.hyperedges {
                assert!(kinds.contains(h.kind.word()), "{at}: {} is a {}", h.id, h.kind.word());
                if let Some(c) = h.control {
                    assert!(controls.contains(c.word()), "{at}: {}", h.id);
                }
                for p in h.pinned() {
                    assert!(ids.contains(p), "{at}: {} pins {p}, which is no node of the IR", h.id);
                }
            }
            for l in &ir.lowerings {
                assert!(ids.contains(l.from.as_str()), "{at}: {} lowers {}", l.id, l.from);
                for t in &l.to {
                    assert!(ids.contains(t.as_str()), "{at}: {} lowers into {t}", l.id);
                }
            }
        }
    }
    for l in [Level::L2, Level::L3, Level::L4, Level::R] {
        assert!(seen_levels.contains(&l), "some node is at {}", l.word());
    }
    assert!(plugin_seen, "the engine-plugin op of tests/trees/serving-ir is built");
}
