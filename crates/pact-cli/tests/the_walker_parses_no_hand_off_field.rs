//! The route walker parses no field of a hand-off (docs/102 §3.1, §6.6, §15
//! test 6: the mutation "parse `kv_transfer_params` in the walker").
//!
//! A hand-off protocol is data: the walker sets the JSON pointers a record's
//! `hand-off-protocol` entry gives it, from the sources it gives, and never
//! reads what a pointer means. If the walker's code knew one connector's
//! field — compared a key with it, built a pointer to it — the next connector
//! would need code. Held here: no segment of any JSON pointer written in a
//! `hand-off-protocol` entry of an engine record or an engine plugin, in
//! `examples/serving` or in any `tests/trees/serving-*` tree, appears as a
//! word in any file under `crates/pact-control/src/walker/`. A pointer is a
//! key of a request edit's `set:` or of a call's `body:`, a copy's
//! `from-response` and `to-request`, a member fact's `pointer`, a
//! `from-response` source, a call's `status-pointer`.
//!
//! A word is a run of letters, digits, `_` and `-`, so a segment is found
//! whole, in code, strings or comments, and never inside a longer word.
//!
//! Mutation, measured: the same scan over a walker text holding the first
//! pointer an entry writes, quoted as a Rust string, finds it
//! (`a_walker_that_names_a_field_is_caught`), so the scan cannot pass by
//! looking at nothing; adding `const F: &str = "/kv_transfer_params";` to
//! `walker/dispatch.rs` fails `the_walker_names_no_pointer_a_record_writes`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pact_doc::Node;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Every engine record and engine plugin of the serving catalogues.
fn records() -> Vec<(PathBuf, Node)> {
    let mut roots = vec![repo().join("examples/serving")];
    let mut trees: Vec<PathBuf> = std::fs::read_dir(repo().join("tests/trees"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("serving-")))
        .collect();
    trees.sort();
    roots.extend(trees);
    let mut out = Vec::new();
    for root in roots {
        for sub in ["engines", "records/engine-plugins"] {
            let mut fs = Vec::new();
            files(&root.join(sub), &mut fs);
            for f in fs.into_iter().filter(|f| f.extension().is_some_and(|x| x == "yaml")) {
                let text = std::fs::read_to_string(&f).unwrap();
                if let Ok(doc) = pact_doc::parse_yaml(&text, camino::Utf8Path::new(&f.to_string_lossy().into_owned())) {
                    out.push((f, doc));
                }
            }
        }
    }
    out
}

fn text(n: Option<&Node>) -> Option<String> {
    n.and_then(Node::as_str).map(|s| s.trim().to_string())
}

fn keys(n: Option<&Node>) -> Vec<String> {
    n.and_then(Node::as_map).map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

fn sources(set: Option<&Node>, out: &mut Vec<String>) {
    for (_, e) in set.and_then(Node::as_map).into_iter().flatten() {
        out.extend(text(e.node.get("from-response")));
    }
}

/// Every JSON pointer an entry writes.
fn pointers_of(entry: &Node) -> Vec<String> {
    let mut out = Vec::new();
    for edit in ["producer-request", "consumer-request", "both-requests"] {
        let set = entry.get(edit).and_then(|e| e.get("set"));
        out.extend(keys(set));
        sources(set, &mut out);
    }
    if let Some(c) = entry.get("copy") {
        out.extend(text(c.get("from-response")));
        out.extend(text(c.get("to-request")));
    }
    for (_, f) in entry.get("member-facts").and_then(Node::as_map).into_iter().flatten() {
        out.extend(text(f.node.get("pointer")));
    }
    if let Some(call) = entry.get("on-producer-failure").and_then(|f| f.get("call")) {
        out.extend(keys(call.get("body")));
        sources(call.get("body"), &mut out);
        out.extend(text(call.get("status-pointer")));
    }
    out
}

/// Every segment of every pointer the records write, unescaped.
fn segments() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (_, doc) in records() {
        let sections = [doc.get("hand-off-protocol"), doc.get("tokens").and_then(|t| t.get("hand-off-protocol"))];
        for section in sections.into_iter().flatten() {
            for (_, e) in section.as_map().into_iter().flatten() {
                for p in pointers_of(&e.node) {
                    for seg in p.split('/').filter(|s| !s.is_empty()) {
                        out.insert(seg.replace("~1", "/").replace("~0", "~"));
                    }
                }
            }
        }
    }
    out
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// `(file, segment)` for every segment a text names.
fn named(texts: &[(String, String)], segments: &BTreeSet<String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (file, text) in texts {
        let w = words(text);
        out.extend(segments.iter().filter(|s| w.contains(*s)).map(|s| (file.clone(), s.clone())));
    }
    out
}

fn walker_texts() -> Vec<(String, String)> {
    let mut fs = Vec::new();
    files(&repo().join("crates/pact-control/src/walker"), &mut fs);
    fs.into_iter()
        .filter(|f| f.extension().is_some_and(|x| x == "rs"))
        .map(|f| (f.to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap()))
        .collect()
}

#[test]
fn the_records_write_pointers_to_hold_the_walker_to() {
    let s = segments();
    assert!(s.len() >= 15, "the connector fixtures write pointers: {s:?}");
    assert!(walker_texts().len() >= 4, "the walker's files are read");
}

#[test]
fn the_walker_names_no_pointer_a_record_writes() {
    let found = named(&walker_texts(), &segments());
    assert!(found.is_empty(), "the walker names a field of a hand-off: {found:?}");
}

#[test]
fn a_walker_that_names_a_field_is_caught() {
    let first = segments().into_iter().next().expect("a segment");
    let mutated = vec![("walker/dispatch.rs".to_string(), format!("const F: &str = \"/{first}\";"))];
    assert_eq!(named(&mutated, &segments()), vec![("walker/dispatch.rs".to_string(), first)]);
}
