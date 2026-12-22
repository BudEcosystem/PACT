//! No serving field, choice or help sentence names a family of models or a
//! vendor's platform (docs/101 §4.12 and §12, test 31).
//!
//! The hole. The serving format is for every kind of model — language,
//! decision, embedding, reranking, image and speech — and a new family is
//! meant to arrive as an engine record and new work kinds, with no schema
//! change. The first draft of docs/101 said "prompt tokens" where it meant
//! what a request brings. One family word in a closed list (`hands-on-every:
//! [request, decode-step]`) or in a help sentence ("the GPUs the prefill pool
//! uses") would make the format that family's, and nothing else would fail.
//!
//! The words: docs/101 test 31 greps for `prefill`, `decode`, `denoise` and
//! `embed`; this test adds `transcribe`, `synthesize`, `diffusion`, `llm`,
//! `cuda`, `nvidia` and `rocm`. The places: the name, help, summary and
//! choices of every serving field (the groups only a host's catalogue
//! reaches, and the serving fields added to `catalog`, `served-by`, `model`
//! and `model-cost`), and the names of the serving groups.
//!
//! One exemption, decided and dated: `route.api` lists the calls a route
//! answers by the names callers send (docs/101 §4.11(j) fixes the list:
//! `chat`, `completions`, `embeddings`, …). `embeddings` there is the name of
//! a call on the wire, not a kind of work, and renaming it would make the
//! route say something no caller sends. The exemption names the one choice;
//! a second hit in the same field fails, and so does the exemption once it no
//! longer matches anything.
//!
//! Measured before this file: nothing read the serving vocabulary for these
//! words.
//!
//! Mutation, measured: adding `decode` to `work.hands-on-every`'s choices (the
//! `&cadence` list), or writing "the prefill pool" into `pool.runs`'s help,
//! fails `no_family_or_platform_word_is_in_the_serving_vocabulary`; both are
//! run below on the real file with the one line changed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pact_diag::Diagnostics;
use pact_schema::from_doc::schema_from_yaml;
use pact_schema::{Field, Schema, Ty};

const WORDS: [&str; 11] = [
    "prefill",
    "decode",
    "denoise",
    "embed",
    "transcribe",
    "synthesize",
    "diffusion",
    "llm",
    "cuda",
    "nvidia",
    "rocm",
];

/// Engines, orchestrators, connectors and vendors, matched as whole words
/// ignoring case: the owner's decision that the schema's vocabulary and the
/// serving diagnostics name no vendor product or company. The engine and
/// vendor names of `no_checker_branches_on_an_engine_name.rs` (`NAMES`), and
/// every render target's own words there (`TARGETS`), which the schema and the
/// CLI never name either: a target is named only by its record and its module.
const NAMES: [&str; 39] = [
    "vllm", "sglang", "tensorrt", "trtllm", "llama", "llamacpp", "ollama", "dynamo", "aibrix",
    "llumnix", "kserve", "triton", "ovms", "openvino", "nixl", "mooncake", "lmcache", "nvidia",
    "cuda", "rocm", "amd", "intel", "gaudi", "habana", "bud",
    // The render targets' own words.
    "dynamographdeployment", "stormservice", "lws", "leaderworkerset", "llminferenceservice", "llmd",
    "inferencepool", "endpointpickerconfig", "slurm", "sbatch", "systemd", "podman", "apptainer", "epp",
];

/// Every name of [`NAMES`] `text` holds as a whole word.
fn vendors_in(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|w| NAMES.contains(&w.as_str()))
        .collect()
}

/// `(field, choice)` pairs allowed to hold a word, each with its reason.
const EXEMPT: [(&str, &str, &str); 1] = [(
    "route.api",
    "embeddings",
    "the name of a call callers send, fixed by docs/101 §4.11(j); not a kind of work",
)];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn schema_of(text: &str) -> Schema {
    let mut diags = Diagnostics::new();
    let schema = schema_from_yaml(text, &mut diags);
    assert!(!diags.has_errors(), "spec/schema.yaml loads clean");
    schema
}

fn groups_in(ty: &Ty, out: &mut Vec<String>) {
    match ty {
        Ty::Group(g) => out.push(g.clone()),
        Ty::ListOf(inner) | Ty::MapOf(inner) => groups_in(inner, out),
        _ => {}
    }
}

fn closure(schema: &Schema, roots: Vec<String>, walk: &dyn Fn(&Field) -> bool) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo = roots;
    while let Some(g) = todo.pop() {
        if !seen.insert(g.clone()) {
            continue;
        }
        if let Some(group) = schema.group(&g) {
            for f in group.fields.iter().filter(|f| walk(f)) {
                groups_in(&f.ty, &mut todo);
            }
        }
    }
    seen
}

/// The serving groups (whole) and the serving fields added to shared groups.
fn serving(schema: &Schema) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut host_roots = Vec::new();
    for g in schema.groups() {
        for f in g.fields.iter().filter(|f| f.host_only) {
            groups_in(&f.ty, &mut host_roots);
        }
    }
    let host = closure(schema, host_roots, &|_| true);
    let mut other_roots = Vec::new();
    for g in schema.groups().filter(|g| !host.contains(&g.name)) {
        for f in g.fields.iter().filter(|f| !f.host_only) {
            groups_in(&f.ty, &mut other_roots);
        }
    }
    let other = closure(schema, other_roots, &|f| !f.host_only);
    let mut groups: BTreeSet<String> = host.difference(&other).cloned().collect();
    groups.extend(["model-part".to_string(), "quantity-prices".to_string()]);
    let mut fields = BTreeSet::new();
    for g in schema.groups() {
        for f in g.fields.iter().filter(|f| f.host_only) {
            fields.insert(format!("{}.{}", g.name, f.name));
        }
    }
    fields.extend(
        ["model.parts", "model.checkpoint-precision", "model.facts", "model-cost.per"]
            .iter()
            .map(ToString::to_string),
    );
    (groups, fields)
}

fn choices(ty: &Ty) -> Vec<String> {
    match ty {
        Ty::OneOf(words) => words.clone(),
        Ty::ListOf(inner) | Ty::MapOf(inner) => choices(inner),
        _ => Vec::new(),
    }
}

/// Every place a word turns up, as one line each.
fn hits(schema: &Schema) -> Vec<String> {
    let (groups, fields) = serving(schema);
    let mut found = Vec::new();
    let mut look = |where_: String, text: &str| {
        let lower = text.to_lowercase();
        for w in WORDS {
            if lower.contains(w) {
                found.push(format!("{where_} holds '{w}': {text:?}"));
            }
        }
        for w in vendors_in(text) {
            found.push(format!("{where_} names '{w}': {text:?}"));
        }
    };
    for g in schema.groups() {
        let whole = groups.contains(&g.name);
        if whole {
            look(format!("group {}", g.name), &g.name);
            look(format!("group {} describe", g.name), &g.describe);
        }
        for f in &g.fields {
            let path = format!("{}.{}", g.name, f.name);
            if !whole && !fields.contains(&path) {
                continue;
            }
            look(format!("{path} name"), &f.name);
            look(format!("{path} help"), &f.help);
            look(format!("{path} summary"), &f.summary);
            for c in choices(&f.ty) {
                if EXEMPT.iter().any(|(p, v, _)| *p == path && *v == c) {
                    continue;
                }
                look(format!("{path} choice"), &c);
            }
        }
    }
    found
}

fn real() -> String {
    std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap()
}

#[test]
fn no_family_or_platform_word_is_in_the_serving_vocabulary() {
    let schema = schema_of(&real());
    let (groups, _) = serving(&schema);
    for g in ["deployment", "pool", "work", "engine", "cluster", "package", "hand-off", "route"] {
        assert!(groups.contains(g), "`{g}` is a serving group");
    }
    assert!(!groups.contains("agent") && !groups.contains("figure"));
    let found = hits(&schema);
    assert!(found.is_empty(), "{}", found.join("\n"));

    // A family's work kind put into a closed list is found.
    let cadence = "choices: &cadence [session, turn, request, phase, chunk, round, step, layer]";
    let text = real();
    assert!(text.contains(cadence), "the cadence list is written once");
    let mutated = text.replacen(cadence, &cadence.replace("step,", "step, decode,"), 1);
    assert!(hits(&schema_of(&mutated)).iter().any(|h| h.contains("'decode'")));

    // So is a family word in a help sentence.
    let help = "help: the work this pool does now, out of what it `can-run`";
    assert!(text.contains(help), "`pool.runs` says what it is");
    let mutated = text.replacen(help, "help: the work the prefill pool does now", 1);
    assert!(hits(&schema_of(&mutated)).iter().any(|h| h.contains("pool.runs help")));
}

#[test]
fn every_exemption_still_matches_a_choice_and_a_word() {
    let schema = schema_of(&real());
    for (path, value, why) in EXEMPT {
        assert!(!why.is_empty());
        let (group, field) = path.split_once('.').unwrap();
        let f = schema
            .group(group)
            .and_then(|g| g.fields.iter().find(|f| f.name == field))
            .unwrap_or_else(|| panic!("{path} is a field"));
        assert!(choices(&f.ty).iter().any(|c| c == value), "{path} still offers `{value}`");
        assert!(WORDS.iter().any(|w| value.contains(w)), "`{value}` still needs its exemption");
    }
}

/// The serving kernel rows and the diagnostics the host's half adds outside
/// the checker (the schema's host-only refusal, the CLI's catalogue
/// validation, and the commands that compile and render a deployment) name
/// no engine or vendor either. The checker itself is read by
/// `no_checker_branches_on_an_engine_name.rs`.
///
/// Mutation, measured: "as vLLM does" written into a serving field's help,
/// or "Bud's gateway" into a kernel row, is found (both run below on the real
/// text with the one line changed); `// tuned for vllm` written into
/// `crates/pact-cli/src/serving/render.rs` fails this test.
#[test]
fn no_engine_or_vendor_is_named_in_the_serving_vocabulary_or_its_messages() {
    let mut found = Vec::new();
    let mut read: Vec<String> = ["spec/kernel.yaml", "crates/pact-schema/src/lib.rs", "crates/pact-cli/src/main.rs"]
        .iter()
        .map(ToString::to_string)
        .collect();
    // The commands that compile and render a host's deployments (phase 2).
    let mut serving: Vec<String> = std::fs::read_dir(repo().join("crates/pact-cli/src/serving"))
        .unwrap()
        .flatten()
        .map(|e| format!("crates/pact-cli/src/serving/{}", e.file_name().to_string_lossy()))
        .filter(|f| f.ends_with(".rs"))
        .collect();
    serving.sort();
    // Phases 3-4 added `demand`, `walk`, `publish`, `observe`, `plan_change`
    // and `bundle` beside the four of phase 2.
    assert!(serving.len() >= 10, "the serving commands are read: {serving:?}");
    assert!(serving.iter().any(|f| f.ends_with("/plan_change.rs")), "{serving:?}");
    read.extend(serving);
    // Phases 5-6: the optimiser IR's table and every file of the crate.
    read.push("spec/serving-ir.yaml".to_string());
    let mut ir = Vec::new();
    rust_files_under(&repo().join("crates/pact-ir/src"), &mut ir);
    ir.sort();
    assert!(ir.iter().any(|f| f.ends_with("crates/pact-ir/src/ir/mod.rs")), "the optimiser IR is read: {ir:?}");
    read.extend(ir);
    for file in &read {
        let text = std::fs::read_to_string(repo().join(file)).unwrap();
        for (n, line) in text.lines().enumerate() {
            for w in vendors_in(line) {
                found.push(format!("{file}:{} names '{w}'", n + 1));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));

    let text = real();
    let help = "help: the work this pool does now, out of what it `can-run`";
    assert!(text.contains(help));
    let mutated = text.replacen(help, "help: the work this pool does now, as vLLM does", 1);
    assert!(hits(&schema_of(&mutated)).iter().any(|h| h.contains("'vllm'")));
    assert_eq!(vendors_in("a row of Bud's gateway"), vec!["bud".to_string()]);
    assert!(vendors_in("a budget, not a vendor").is_empty());
}

/// Every `.rs` file under `dir`, recursively, as a repository-relative path.
fn rust_files_under(dir: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files_under(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p.strip_prefix(repo()).unwrap_or(&p).to_string_lossy().into_owned());
        }
    }
}
