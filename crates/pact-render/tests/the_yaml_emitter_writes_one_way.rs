//! **The YAML emitter** (plan §5.8): block style, keys in the value's order,
//! strings double-quoted with JSON's escapes, and what it writes reads back as
//! the value it was given.
//!
//! Mutation, measured: strings written bare instead of quoted makes
//! `every_string_is_quoted_and_reads_back` fail (`"yes"` reads back as a
//! yes/no and `"8000"` as a number).

use pact_render::yaml::{emit, emit_all};
use serde_json::json;

#[test]
fn a_document_is_written_in_block_style_in_its_own_order() {
    let v = json!({"kind": "Workload", "spec": {"replicas": 2, "list": [{"a": 1, "b": [true, null]}, "x"], "empty": {}, "none": []}});
    assert_eq!(
        emit(&v),
        "\"kind\": \"Workload\"\n\"spec\":\n  \"replicas\": 2\n  \"list\":\n    - \"a\": 1\n      \"b\":\n        - true\n        - null\n    - \"x\"\n  \"empty\": {}\n  \"none\": []\n"
    );
}

#[test]
fn every_string_is_quoted_and_reads_back() {
    let v = json!({"yes": "yes", "port": "8000", "line": "a: b # c\n\"q\"", "n": 1.5, "nested": [[1, 2], []]});
    let text = emit(&v);
    let back = pact_doc::parse_yaml(&text, camino::Utf8Path::new("x.yaml")).unwrap().to_json();
    assert_eq!(back, v, "{text}");
}

#[test]
fn documents_are_joined_by_three_dashes() {
    assert_eq!(emit_all(&[json!({"a": 1}), json!({"b": 2})]), "\"a\": 1\n---\n\"b\": 2\n");
}
