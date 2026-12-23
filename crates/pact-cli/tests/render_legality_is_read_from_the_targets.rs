//! **Render legality is read from the targets** (docs/102 §7.3 "Render
//! legality"; plan §4.1; slice S1).
//!
//! Per node and per target the deployment was rendered on (`pact ir
//! --target …`), from that target's own render outcome — never its name:
//! `refused(<rule>)` when the target refused one of the node's spec paths,
//! `unrendered` (with the target's why) when it left one out, `renders`
//! otherwise; a plugin op with no rewrite whose `decomposes:` names it is
//! `opaque`. No target, no legality.
//!
//! - moe-pd on two targets: the writers' unit is refused by the target that
//!   cannot carry expert parallelism and renders on the other; the readers'
//!   unit renders on both;
//! - chat-b-pd: a scorer the gateway has no strategy for is unrendered, with
//!   the target's own why;
//! - `tests/trees/serving-ir` `ir-plugin`: the plugin's work is opaque.
//!
//! Mutations, measured (in `build/legality.rs`), each failing the test
//! named: ignoring a target's refusals
//! (`a_target_that_refuses_a_path_refuses_the_node_that_holds_it`);
//! ignoring what it leaves unrendered
//! (`a_path_a_target_leaves_out_is_unrendered_with_its_why`); giving a plugin
//! op with no decomposition `renders`
//! (`a_plugin_op_is_opaque_and_no_target_means_no_legality`).

mod pact_ir_support;
mod serving_support;

use serde_json::Value;
use serving_support::{copy_tree, example, fresh, ir};

fn legality<'a>(ir: &'a Value, id: &str) -> &'a Vec<Value> {
    ir["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap_or_else(|| panic!("no node {id}"))["legality"]
        .as_array()
        .unwrap()
}

fn on<'a>(l: &'a [Value], target: &str) -> &'a Value {
    l.iter().find(|x| x["target"] == target).unwrap_or_else(|| panic!("no legality on {target}: {l:?}"))
}

#[test]
fn a_target_that_refuses_a_path_refuses_the_node_that_holds_it() {
    let run = ir(example().join("deployments/moe-pd"), &["--json", "--target", "kserve", "--target", "aibrix"]);
    assert!(run.ok(), "{}", run.stderr);
    let v = run.json();
    let writers = legality(&v, "moe-pd#pool/writers/unit");
    assert_eq!(on(writers, "kserve")["legal"], "refused");
    assert_eq!(on(writers, "kserve")["rule"], "serving/an-unrenderable-required-field");
    assert_eq!(on(writers, "aibrix")["legal"], "renders");
    assert_eq!(on(writers, "aibrix")["mode"], "native");
    let readers = legality(&v, "moe-pd#pool/readers/unit");
    assert_eq!(on(readers, "kserve")["legal"], "renders");
    assert_eq!(on(legality(&v, "moe-pd#pool/writers"), "kserve")["legal"], "renders", "the pool holds none of the unit's paths");
    // R nodes are not rendered: no legality.
    let r = v["nodes"].as_array().unwrap().iter().find(|n| n["level"] == "R").unwrap();
    assert!(r["legality"].as_array().unwrap().is_empty());
}

#[test]
fn a_path_a_target_leaves_out_is_unrendered_with_its_why() {
    let v = ir(example().join("deployments/chat-b-pd"), &["--json", "--target", "aibrix"]).json();
    let scorer = on(legality(&v, "chat-b-pd#route/chooser/kv-transfer-cost"), "aibrix");
    assert_eq!(scorer["legal"], "unrendered");
    assert!(scorer["why"].as_str().unwrap().contains("no strategy spelled for scorer 'kv-transfer-cost'"), "{scorer}");
    assert_eq!(on(legality(&v, "chat-b-pd#work/read-prompt"), "aibrix")["legal"], "renders");
}

#[test]
fn a_plugin_op_is_opaque_and_no_target_means_no_legality() {
    let root = pact_ir_support::ir_tree(fresh, copy_tree);
    let v = ir(root.join("deployments/ir-plugin"), &["--json", "--target", "aibrix"]).json();
    let plugin = on(legality(&v, "ir-plugin#work/write-answer"), "aibrix");
    assert_eq!(plugin["legal"], "opaque");
    assert_eq!(on(legality(&v, "ir-plugin#work/read-prompt"), "aibrix")["legal"], "renders");
    let none = ir(root.join("deployments/ir-plugin"), &["--json"]).json();
    for n in none["nodes"].as_array().unwrap() {
        assert!(n["legality"].as_array().unwrap().is_empty(), "{}", n["id"]);
    }
}
