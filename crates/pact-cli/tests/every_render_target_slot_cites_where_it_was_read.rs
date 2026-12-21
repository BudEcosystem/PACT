//! **Every place a renderer writes cites where it was read** (plan §5.2).
//!
//! A render-target or substrate record is target knowledge: every object
//! kind, slot alternative, co-writer, limit and supplied variable in it says
//! where in the upstream sources it was read — `read from <project>
//! <file>:<line>` (or a range of lines), the file relative to the project —
//! or, only where no source holds the interface, `unverified:` and why. Every
//! `unverified:` entry is printed, so none is forgotten; and no record holds a
//! path of the machine it was written on.
//!
//! What is read: every `records/render-targets/*.yaml` and
//! `records/substrates/*.yaml` of `examples/serving` and of every
//! `tests/trees/serving-*` catalogue.
//!
//! Mutation, measured: a slot with no `read-from:`, one reading
//! `read from the docs`, and one naming a file by its absolute path are each
//! refused (all three run below on the real substrate record with one line
//! changed).

use std::path::{Path, PathBuf};

use pact_doc::{Node, Value};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The record files of every catalogue in the repository.
fn records() -> Vec<PathBuf> {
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
        for subject in ["render-targets", "substrates"] {
            let dir = root.join("records").join(subject);
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "yaml")).collect();
            files.sort();
            out.extend(files);
        }
    }
    out
}

/// Why a `read-from:` does not read, if it does not.
fn faulty(text: &str) -> Option<&'static str> {
    let t = text.trim();
    for local in ["/Users/", "/home/", "/private/", "/tmp/", "/var/", "C:\\"] {
        if t.contains(local) {
            return Some("it names a path on the machine it was written on");
        }
    }
    if let Some(why) = t.strip_prefix("unverified:") {
        return (why.trim().is_empty()).then_some("an `unverified:` entry says why");
    }
    let Some(rest) = t.strip_prefix("read from ") else {
        return Some("it reads neither `read from <project> <file>:<line>` nor `unverified: …`");
    };
    let mut parts = rest.splitn(2, ' ');
    let (Some(project), Some(place)) = (parts.next(), parts.next()) else {
        return Some("it names a project and then a file");
    };
    if project.is_empty() || !project.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Some("the project is one word");
    }
    let Some((file, lines)) = place.rsplit_once(':') else {
        return Some("the file is followed by `:<line>`");
    };
    if file.starts_with('/') || file.contains("..") || file.contains(' ') || file.is_empty() {
        return Some("the file is relative to the project");
    }
    let ok = lines.split('-').count() <= 2 && lines.split('-').all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    (!ok).then_some("the line is a number, or two joined by `-`")
}

/// Every place in a record that must cite, with its `read-from:` (empty when
/// missing).
fn citations(doc: &Node) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let read = |n: &Node| n.get("read-from").and_then(Node::as_str).unwrap_or("").to_string();
    for section in ["objects", "co-writers", "limits", "supplies"] {
        for (k, e) in doc.get(section).and_then(Node::as_map).into_iter().flatten() {
            out.push((format!("{section}.{k}"), read(&e.node)));
        }
    }
    for (k, e) in doc.get("slots").and_then(Node::as_map).into_iter().flatten() {
        match &e.node.value {
            Value::List(alts) => {
                for (i, a) in alts.iter().enumerate() {
                    out.push((format!("slots.{k}[{i}]"), read(a)));
                }
            }
            _ => out.push((format!("slots.{k}"), String::new())),
        }
    }
    out
}

fn problems(path: &Path, text: &str) -> (Vec<String>, Vec<String>) {
    let doc = pact_doc::parse_yaml(text, camino::Utf8Path::new("record.yaml")).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
    let name = path.strip_prefix(repo()).unwrap_or(path).display().to_string();
    let mut bad = Vec::new();
    let mut unverified = Vec::new();
    for (place, cite) in citations(&doc) {
        if cite.trim().is_empty() {
            bad.push(format!("{name}: {place} says nowhere where it was read"));
        } else if let Some(why) = faulty(&cite) {
            bad.push(format!("{name}: {place} — {why}: {cite:?}"));
        } else if cite.trim().starts_with("unverified:") {
            unverified.push(format!("{name}: {place}: {cite}"));
        }
    }
    (bad, unverified)
}

#[test]
fn every_slot_object_and_co_writer_cites_a_source_or_says_it_is_unverified() {
    let files = records();
    assert!(files.iter().any(|f| f.ends_with("records/substrates/kubernetes.yaml")), "the substrate record is read");
    let mut bad = Vec::new();
    let mut unverified = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let (b, u) = problems(f, &text);
        bad.extend(b);
        unverified.extend(u);
    }
    eprintln!("{} unverified citation(s):", unverified.len());
    for u in &unverified {
        eprintln!("  {u}");
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_slot_that_cites_nothing_or_cites_badly_is_found() {
    let path = repo().join("examples/serving/records/substrates/kubernetes.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    let anchor = r#"    - {path: image, within: "spec.containers[]", read-from: "#;
    assert!(text.contains(anchor), "the substrate record writes the image slot");
    let line = text.lines().find(|l| l.starts_with(anchor)).unwrap();
    for broken in [
        r#"    - {path: image, within: "spec.containers[]"}"#.to_string(),
        r#"    - {path: image, within: "spec.containers[]", read-from: "read from the docs"}"#.to_string(),
        format!(r#"    - {{path: image, within: "spec.containers[]", read-from: "read from dynamo {}/x.mdx:3"}}"#, "/Users/someone"),
    ] {
        let (bad, _) = problems(&path, &text.replacen(line, &broken, 1));
        assert_eq!(bad.len(), 1, "{broken}: {bad:?}");
    }
    assert_eq!(faulty("read from gateway-api-inference-extension site-src/reference/spec.md:169"), None);
    assert_eq!(faulty("read from kserve pkg/apis/serving/v1alpha1/llm_inference_service_types.go:120-127"), None);
    assert_eq!(faulty("unverified: the tool's manual, `--nodes`; no clone holds it"), None);
    assert!(faulty("unverified:").is_some());
    assert!(faulty("read from kserve ../x.go:1").is_some());
}
