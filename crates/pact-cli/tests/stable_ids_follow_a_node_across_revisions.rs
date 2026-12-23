//! **Stable ids follow a node across revisions; its signature moves with
//! its content** (docs/102 §7.2 identity: "a stable id … and a separate
//! content signature, so measurements follow a node across revisions";
//! plan §2.4; slice S1).
//!
//! Two revisions of chat-b-pd — the writers' ceiling raised, a pool's
//! layout and a keep's tier changed, the order of two pools in the file
//! swapped — build IRs with the same node ids at every level that comes from
//! the spec. The signature of each node whose content changed moves; the
//! signature of every node that did not stays. An id is never a list
//! position: reordering moves no id and no signature.
//!
//! Mutation, measured (in `build/lower.rs`): not filing the fields-table
//! rows and attribute rows on the nodes that hold them (`place` filing
//! nothing): the writers' pool keeps its signature when its ceiling moves,
//! and `ids_stay_and_signatures_move_with_content` fails. The reordering
//! test holds the resolved deployment's order through the IR; no mutation
//! of S1's files was found that it alone catches (the resolved deployment
//! sorts every list by id before the IR reads it) — it is kept as the
//! determinism rule's witness.

mod pact_ir_support;
mod serving_support;

use std::collections::BTreeMap;

use serving_support::{edited_example, example};

fn sigs(root: &str) -> BTreeMap<String, String> {
    let c = pact_ir_support::checked(std::path::Path::new(root));
    let b = pact_ir_support::one(&c, "chat-b-pd");
    b.ir.nodes.iter().filter(|n| n.level.rank().is_none_or(|r| r >= 2)).map(|n| (n.id.clone(), n.sig.clone())).collect()
}

#[test]
fn ids_stay_and_signatures_move_with_content() {
    let before = sigs(example().to_str().unwrap());
    let after = sigs(&edited_example(&[
        ("deployments/chat-b-pd/deployment.yaml", "writers: {at-least: 1, at-most: 16", "writers: {at-least: 1, at-most: 12"),
        ("deployments/chat-b-pd/deployment.yaml", "nvme: {holds: 2 TB}", "nvme: {holds: 4 TB}"),
    ]));
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>(), "the same ids");
    let moved: Vec<&String> = before.keys().filter(|id| before[*id] != after[*id]).collect();
    assert!(moved.contains(&&"chat-b-pd#pool/writers".to_string()), "{moved:?}");
    assert!(moved.contains(&&"chat-b-pd#keep/conversations/tier/nvme".to_string()), "{moved:?}");
    for unmoved in ["chat-b-pd#pool/readers", "chat-b-pd#work/read-prompt", "chat-b-pd#keep/conversations/tier/host", "chat-b-pd#pool/readers/unit"] {
        assert!(!moved.contains(&&unmoved.to_string()), "{unmoved} did not change: {moved:?}");
    }
    assert!(before.values().all(|s| s.starts_with("sha256:")));
}

#[test]
fn reordering_moves_no_id_and_no_signature() {
    let before = sigs(example().to_str().unwrap());
    let text = std::fs::read_to_string(example().join("deployments/chat-b-pd/deployment.yaml")).unwrap();
    let readers = "  readers:\n    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on: {devices: [{class: gpu-80g}]}\n";
    let writers = readers.replace("readers", "writers");
    assert!(text.contains(&format!("{readers}{writers}")), "chat-b-pd drifted");
    let after = sigs(&edited_example(&[("deployments/chat-b-pd/deployment.yaml", &format!("{readers}{writers}"), &format!("{writers}{readers}"))]));
    assert_eq!(before, after);
}
