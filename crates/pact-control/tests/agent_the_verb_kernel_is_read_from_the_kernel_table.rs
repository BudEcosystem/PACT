//! The engine agent's verbs are one closed list, `spec/kernel.yaml`
//! `kernels.verbs` (docs/102 §4.6, §6.4): the checker reads it from that
//! file (`pact_loader::serving::verbs::kernel`), and the one Rust list the
//! engine agent keeps, `pact_control::agent::VERBS`, is held equal to it here
//! — so a verb is added in one place, as a spec release, or the build fails.
//! And a change of the adapters a pool has loaded is of class E, read from
//! `spec/serving-change.yaml` (docs/101 §4.11g).
//!
//! Mutation, measured: removing `metrics` from `agent::VERBS` fails
//! `the_rust_verb_list_is_the_kernel_table`. Moving a word from `proposed:`
//! to `members:` (what integration does when a fixture first writes it)
//! does not, by design: the lists are compared sorted. The class row is
//! S6's table, not mutated here: the test names the row and its place.

use pact_control::agent::{CallShape, VERBS};
use pact_control::change::Class;
use pact_loader::serving::{lock, text_of, verbs};

#[test]
fn the_rust_verb_list_is_the_kernel_table() {
    let mut rust: Vec<String> = VERBS.iter().map(|v| (*v).to_string()).collect();
    rust.sort();
    let mut table = verbs::kernel();
    table.sort();
    // One list: the same words, each once. Their order is the table's to
    // keep (a word moved from `proposed:` to `members:` reorders it).
    assert_eq!(rust.len(), VERBS.len());
    assert_eq!(rust, table, "agent::VERBS holds exactly the kernel table's verbs");
}

#[test]
fn the_call_shapes_are_the_schema_and_kernel_lists() {
    let doc = pact_doc::parse_yaml(verbs::SPEC_KERNEL, camino::Utf8Path::new("spec/kernel.yaml")).unwrap();
    let shapes = doc.get("kernels").and_then(|k| k.get("call-shapes")).unwrap();
    let mut listed: Vec<String> = shapes.get("members").and_then(pact_doc::Node::as_map).unwrap().keys().cloned().collect();
    listed.extend(pact_loader::serving::words(shapes.get("proposed")));
    listed.sort();
    let mut rust: Vec<String> = CallShape::WORDS.iter().map(|w| (*w).to_string()).collect();
    rust.sort();
    assert_eq!(rust, listed);
}

#[test]
fn a_change_of_the_loaded_adapters_is_of_class_e() {
    let table = lock::serving_change().expect("spec/serving-change.yaml reads");
    let rows = table.get("classes").and_then(pact_doc::Node::as_list).unwrap();
    let field = |r: &pact_doc::Node, k: &str| r.get(k).and_then(text_of).unwrap_or_default();
    let at = rows
        .iter()
        .position(|r| field(r, "path") == "pools.*.adapters.loaded.**")
        .expect("a class row for the loaded adapters");
    assert_eq!(Class::from_word(&field(&rows[at], "class")), Some(Class::E));
    let live = rows.iter().position(|r| field(r, "bound-at") == "live").expect("the bound-at: live row");
    assert!(at < live, "first matching row wins: the adapters row is read before the bound-at rows");
}
