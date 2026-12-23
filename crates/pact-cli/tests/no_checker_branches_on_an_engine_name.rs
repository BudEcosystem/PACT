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
//! Phase 2 widened it (docs/102 §15 test 2, "the walker, reconciler,
//! renderers and checker"): the resolved deployment, the lock and the launch
//! checks (`serving/resolved/`, `serving/lock.rs`, `serving/launch.rs`, all
//! under `serving/`), the whole render crate (`crates/pact-render/src/`) and
//! the commands that compile and render (`crates/pact-cli/src/serving/`).
//! Engine and vendor names are refused in all of them. A render TARGET's name
//! is refused too, except in that target's own module
//! (`crates/pact-render/src/targets/<target>.rs` or the folder of that name):
//! the harness, the pod template, the lock and the CLI know targets only as
//! records.
//!
//! Phases 3-4 widened it again: the control plane's pure halves
//! (`crates/pact-control/src/`, every file below it) and the two tables they
//! read (`spec/serving-change.yaml`, `spec/serving-gate.yaml`). The new crate
//! has no target module, so a render target's name is refused anywhere in it.
//!
//! Phases 5-6 widened it once more: the optimiser IR
//! (`crates/pact-ir/src/`, every file below it) and its table
//! (`spec/serving-ir.yaml`). It has no target module either. Mutation,
//! measured: dropping the crate from `files()` fails the must-read
//! assertion of `no_engine_or_vendor_is_named`.
//!
//! The ports widened it to the two halves outside Rust that decide the same
//! tables: `adapters/python/src/pact_adapters/serving/` and
//! `adapters/typescript/src/serving/`. No target module there either.
//! Mutation, measured: `if engine == "vllm": pass` appended to `budget.py`
//! and `// as dynamo does` to `budget.ts` each fail one of the two tests, and
//! dropping either folder from `files()` fails the must-read assertion.
//!
//! Measured before this file: nothing read these files for names.
//!
//! Mutation, measured: the branch docs/102 names, `if engine == "vllm"`,
//! written into any of these files fails `no_engine_or_vendor_is_named`; the
//! same scan is run below on that line so the test cannot pass by reading
//! nothing. `if target == "dynamo"` written into
//! `crates/pact-render/src/harness.rs` fails `no_target_is_named_outside_its_own_module`,
//! and the same line in `targets/dynamo.rs` passes it (both run below).

use std::path::{Path, PathBuf};

/// Engines, orchestrators, connectors and vendors a serving check could be
/// tempted to branch on. Matched as whole words, ignoring case.
const NAMES: [&str; 22] = [
    "vllm",
    "sglang",
    "tensorrt",
    "trtllm",
    "llama",
    "llamacpp",
    "ollama",
    "llumnix",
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

/// Render targets, by the module under `crates/pact-render/src/targets/` that
/// alone may name them, each with the names that are that target's. Matched
/// as whole words ignoring case; `llm-d` is also found written with its
/// hyphen.
const TARGETS: [(&str, &[&str]); 7] = [
    ("dynamo", &["dynamo", "dynamographdeployment"]),
    ("aibrix", &["aibrix", "stormservice"]),
    ("lws", &["lws", "leaderworkerset"]),
    ("kserve", &["kserve", "llminferenceservice"]),
    ("inference_gateway", &["llmd", "llm-d", "inferencepool", "endpointpickerconfig"]),
    ("slurm", &["slurm", "sbatch"]),
    ("bare_metal", &["systemd"]),
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files() -> Vec<PathBuf> {
    fn under(dir: &Path, kind: &str, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
            let p = e.path();
            if p.is_dir() {
                under(&p, kind, out);
            } else if p.extension().is_some_and(|x| x == kind) {
                out.push(p);
            }
        }
    }
    let root = repo();
    let mut out = Vec::new();
    under(&root.join("crates/pact-loader/src/serving"), "rs", &mut out);
    under(&root.join("crates/pact-render/src"), "rs", &mut out);
    under(&root.join("crates/pact-cli/src/serving"), "rs", &mut out);
    under(&root.join("crates/pact-control/src"), "rs", &mut out);
    under(&root.join("crates/pact-ir/src"), "rs", &mut out);
    under(&root.join("adapters/python/src/pact_adapters/serving"), "py", &mut out);
    under(&root.join("adapters/typescript/src/serving"), "ts", &mut out);
    for f in [
        "crates/pact-loader/src/hardware.rs",
        "crates/pact-loader/src/kindfiles.rs",
        "spec/serving-fit.yaml",
        "spec/hardware-fit.yaml",
        "spec/serving-change.yaml",
        "spec/serving-gate.yaml",
        "spec/serving-ir.yaml",
    ] {
        out.push(root.join(f));
    }
    out
}

/// Every target name `text` holds, with its line and the module that may
/// hold it.
fn targets_named(text: &str) -> Vec<(usize, String, &'static str)> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
        for &(module, names) in &TARGETS {
            for name in names {
                let hit = if name.contains('-') {
                    lower
                        .match_indices(name)
                        .any(|(i, _)| {
                            let before = lower[..i].chars().next_back();
                            let after = lower[i + name.len()..].chars().next();
                            !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric())
                        })
                } else {
                    words.contains(name)
                };
                if hit {
                    found.push((n + 1, (*name).to_string(), module));
                }
            }
        }
    }
    found
}

/// The target module a file is, if it is one: `targets/<m>.rs` or a file
/// under `targets/<m>/`.
fn target_module(path: &Path) -> Option<String> {
    let rel = path.strip_prefix(repo().join("crates/pact-render/src/targets")).ok()?;
    let first = rel.components().next()?.as_os_str().to_string_lossy().into_owned();
    Some(first.trim_end_matches(".rs").to_string())
}

#[test]
fn no_target_is_named_outside_its_own_module() {
    let mut found = Vec::new();
    for path in files() {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mine = target_module(&path);
        let registry = path.ends_with("crates/pact-render/src/targets/mod.rs");
        let lines: Vec<&str> = text.lines().collect();
        for (line, name, module) in targets_named(&text) {
            // The registry names each target once to declare it and once to
            // list it (plan §13); nowhere else in it.
            if registry && registers(lines[line - 1], module) {
                continue;
            }
            if mine.as_deref() != Some(module) {
                found.push(format!(
                    "{}:{line} names the render target '{name}', which only targets/{module}.rs may",
                    path.strip_prefix(repo()).unwrap_or(&path).display()
                ));
            }
        }
    }
    assert!(found.is_empty(), "outside its own module a target is a record's name, never a word in Rust:\n{}", found.join("\n"));

    // The scan reads something, and the exemption is the module's own.
    let line = "    if target == \"dynamo\" {";
    assert_eq!(targets_named(line), vec![(1, "dynamo".to_string(), "dynamo")]);
    assert_eq!(targets_named("// renders an llm-d picker config")[0].1, "llm-d");
    assert!(targets_named("let slurmish = 1; // a slurry").is_empty());
    let root = repo().join("crates/pact-render/src/targets");
    assert_eq!(target_module(&root.join("dynamo.rs")).as_deref(), Some("dynamo"));
    assert_eq!(target_module(&root.join("lws/mod.rs")).as_deref(), Some("lws"));
    assert_eq!(target_module(&repo().join("crates/pact-render/src/harness.rs")), None);
    // The control plane has no target module: a target named there is refused.
    assert_eq!(target_module(&repo().join("crates/pact-control/src/change/mod.rs")), None);
    assert!(files().contains(&repo().join("crates/pact-control/src/walker/mod.rs")));
    // Nor has the optimiser IR (phases 5-6): its files are read, and a
    // target named there is refused.
    assert_eq!(target_module(&repo().join("crates/pact-ir/src/ir/mod.rs")), None);
    assert!(files().contains(&repo().join("crates/pact-ir/src/build/mod.rs")));
    // The registry's exemption covers its declaration and its list, never a branch.
    assert!(registers("pub mod dynamo;", "dynamo"));
    assert!(registers("    let mut all = vec![&aibrix::Aibrix, &dynamo::Dynamo];", "dynamo"));
    assert!(!registers("    if target == \"dynamo\" {", "dynamo"));
}

/// Whether a line of the registry (`targets/mod.rs`) only declares `module`
/// (`pub mod <module>;`) or lists its renderer (`&<module>::…`).
fn registers(line: &str, module: &str) -> bool {
    line.trim() == format!("pub mod {module};") || line.contains(&format!("&{module}::"))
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
    assert!(files.len() >= 30, "the serving, render and command modules are found ({})", files.len());
    for must in [
        "crates/pact-loader/src/serving/resolved/build.rs",
        "crates/pact-loader/src/serving/lock.rs",
        "crates/pact-render/src/harness.rs",
        "crates/pact-cli/src/serving/render.rs",
        "crates/pact-control/src/lib.rs",
        "crates/pact-control/src/change/mod.rs",
        "crates/pact-cli/src/serving/plan_change.rs",
        "spec/serving-change.yaml",
        "spec/serving-gate.yaml",
        // Phases 5-6: the optimiser IR and its table.
        "crates/pact-ir/src/lib.rs",
        "crates/pact-ir/src/ir/mod.rs",
        "spec/serving-ir.yaml",
        // The ports of the serving tables.
        "adapters/python/src/pact_adapters/serving/budget.py",
        "adapters/python/src/pact_adapters/serving/planner.py",
        "adapters/typescript/src/serving/budget.ts",
        "adapters/typescript/src/serving/planner.ts",
    ] {
        assert!(files.contains(&repo().join(must)), "{must} is read");
    }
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
