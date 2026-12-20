//! The serving checker names no engine and no vendor (docs/102 §15, test 2;
//! docs/101 §4.12).
//!
//! The hole. Every serving rule holds a deployment to the records it names:
//! what an engine can do is read from `engines/<name>.yaml`, never from the
//! checker. The quickest fix for any one engine's quirk is a branch on its
//! name — `if engine == "<name>"` — and from then on a fresh engine with the
//! same quirk is checked differently, a renamed record changes what passes,
//! and the "no code for a new architecture" line (docs/102 §3.1) is broken by
//! one line nobody reviews as a design change.
//!
//! What is read: the shipping Rust that checks a host's catalogue —
//! `crates/pact-loader/src/serving/`, `hardware.rs` (the memory fit) and
//! `kindfiles.rs` (how a catalogue's folders are read) — and the fit tables
//! that Rust reads, `spec/serving-fit.yaml` and `spec/hardware-fit.yaml`.
//! Every word in them, comments included, is held to a list of engine,
//! orchestrator and vendor names. Engine names belong in example records and
//! fixtures only.
//!
//! Measured before this file: nothing read these files for names.
//!
//! Mutation, measured: the branch docs/102 names, `if engine == "vllm"`,
//! written into any of these files fails `no_engine_or_vendor_is_named`; the
//! same scan is run below on that line so the test cannot pass by reading
//! nothing.

use std::path::{Path, PathBuf};

/// Engines, orchestrators, connectors and vendors a serving check could be
/// tempted to branch on. Matched as whole words, ignoring case.
const NAMES: [&str; 25] = [
    "vllm",
    "sglang",
    "tensorrt",
    "trtllm",
    "llama",
    "llamacpp",
    "ollama",
    "dynamo",
    "aibrix",
    "llumnix",
    "kserve",
    "triton",
    "ovms",
    "openvino",
    "nixl",
    "mooncake",
    "lmcache",
    "nvidia",
    "cuda",
    "rocm",
    "amd",
    "intel",
    "gaudi",
    "habana",
    "bud",
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files() -> Vec<PathBuf> {
    fn under(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
            let p = e.path();
            if p.is_dir() {
                under(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let root = repo();
    let mut out = Vec::new();
    under(&root.join("crates/pact-loader/src/serving"), &mut out);
    for f in [
        "crates/pact-loader/src/hardware.rs",
        "crates/pact-loader/src/kindfiles.rs",
        "spec/serving-fit.yaml",
        "spec/hardware-fit.yaml",
    ] {
        out.push(root.join(f));
    }
    out
}

/// Every name of [`NAMES`] that `text` holds as a whole word, with its line.
fn named(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for word in line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            let word = word.to_ascii_lowercase();
            if NAMES.contains(&word.as_str()) {
                found.push((n + 1, word));
            }
        }
    }
    found
}

#[test]
fn no_engine_or_vendor_is_named() {
    let files = files();
    assert!(files.len() >= 14, "the serving modules are found ({})", files.len());
    let mut found = Vec::new();
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (line, word) in named(&text) {
            found.push(format!(
                "{}:{line} names '{word}'",
                path.strip_prefix(repo()).unwrap_or(path).display()
            ));
        }
    }
    assert!(
        found.is_empty(),
        "a serving check reads what an engine can do from its record, never from its name:\n{}",
        found.join("\n")
    );

    // The branch docs/102 test 2 names is found, so the scan reads something.
    assert_eq!(named("    if engine == \"vllm\" {"), vec![(1, "vllm".to_string())]);
    assert_eq!(named("// tuned for TensorRT-LLM"), vec![(1, "tensorrt".to_string())]);
    assert!(named("let bundle = budget(); // a fit, not a vendor").is_empty());
}
