//! **Every family loads and checks** (docs/101 §4.12, acceptance test 32).
//!
//! Nothing in the serving format names a family of model. A family is a set of
//! facts in an engine record and a model row. The only way to show that holds
//! is a catalogue in which every family PACT serves today is a deployment that
//! loads and checks clean. That catalogue is `examples/serving`: language on
//! two engines, decision, embedding, reranking, image, speech to text and text
//! to speech.
//!
//! The hole, measured before: the first draft of docs/101 reached only the
//! language family, and nothing would have noticed a format that could only
//! say "prompt tokens" and "per word". The worked catalogue did not exist, so
//! no test held any family but language.
//!
//! What is held:
//! - `pact check examples/serving --deny-warnings` exits 0 and says nothing at
//!   all. [`ALLOWED`] lists the diagnostics allowed through, and it is empty.
//! - For each of the seven families, a row of that family's kind is served by
//!   a deployment of the catalogue, that deployment exists, and it binds that
//!   row (a pool of it serves the model, or a work names it).
//! - Language is served on two engines.
//!
//! Mutation, measured: load only the language deployments (delete every other
//! deployment folder and the `deployment:` lines of their rows).
//! [`a_catalogue_with_only_language_deployments_is_caught`] makes that copy,
//! and [`missing_families`], the same function the first tests use, names the
//! six other families as missing.

mod serving_support;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;
use serving_support::{check_with, copy_tree, fresh, pact, repo};

/// Diagnostics the worked catalogue is allowed to draw under
/// `--deny-warnings`, as `(severity, rule)`. None: it is clean.
const ALLOWED: &[(&str, &str)] = &[];

/// The seven families and the model `kind` that marks each. A row with no
/// `kind:` is `language`, the schema's default.
const FAMILIES: [(&str, &str); 7] = [
    ("language", "language"),
    ("decision", "decision"),
    ("embedding", "embedding"),
    ("reranking", "reranking"),
    ("image", "image-generation"),
    ("speech to text", "transcription"),
    ("text to speech", "speech"),
];

fn catalogue() -> PathBuf {
    repo().join("examples/serving")
}

/// The merged catalogue, as `pact show` prints it.
fn show(path: &Path) -> Value {
    let out = pact().arg("show").arg(path).output().expect("pact runs");
    assert!(
        out.status.success(),
        "pact show {} failed:\n{}{}",
        path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("pact show prints JSON")
}

fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(items)) => items.iter().filter_map(|i| i.as_str().map(str::to_string)).collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// Whether the merged deployment `d` binds the model `model`: a pool serves
/// it, or a work names it.
fn binds(d: &Value, model: &str) -> bool {
    let pools = d["pools"].as_object().into_iter().flatten();
    let works = d["work"].as_object().into_iter().flatten();
    pools.map(|(_, p)| p).any(|p| strings(p.get("models")).iter().any(|m| m == model))
        || works.map(|(_, w)| w).any(|w| w.get("model").and_then(Value::as_str) == Some(model))
}

/// The families of [`FAMILIES`] no deployment of `shown` serves: none of its
/// rows of that kind is served by a deployment that exists and binds it.
fn missing_families(shown: &Value) -> Vec<String> {
    let mut missing = Vec::new();
    for (family, kind) in FAMILIES {
        if served_by(shown, kind).is_empty() {
            missing.push(format!("{family} (`kind: {kind}`)"));
        }
    }
    missing
}

/// The deployments of `shown` that exist, serve a row of `kind` by its
/// `served-by.deployment`, and bind that row; with the engines their pools run.
fn served_by(shown: &Value, kind: &str) -> Vec<(String, BTreeSet<String>)> {
    let mut out = Vec::new();
    for (model, row) in shown["models"].as_object().into_iter().flatten() {
        let row_kind = row.get("kind").and_then(Value::as_str).unwrap_or("language");
        if row_kind != kind {
            continue;
        }
        for line in row["served-by"].as_array().into_iter().flatten() {
            let Some(name) = line.get("deployment").and_then(Value::as_str) else {
                continue;
            };
            let Some(d) = shown["deployments"].get(name) else {
                continue;
            };
            if !binds(d, model) {
                continue;
            }
            let engines = d["pools"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, p)| p.get("engine").and_then(Value::as_str).map(str::to_string))
                .collect();
            out.push((name.to_string(), engines));
        }
    }
    out
}

#[test]
fn the_worked_catalogue_checks_clean_with_warnings_denied() {
    let out = check_with(&["--deny-warnings"], catalogue());
    let unexpected: Vec<_> = out
        .told
        .iter()
        .filter(|(sev, rule)| !ALLOWED.iter().any(|(s, r)| s == sev && r == rule))
        .collect();
    assert!(
        out.ok && unexpected.is_empty(),
        "pact check examples/serving --deny-warnings must be clean; it said {unexpected:?}:\n{}",
        out.stdout
    );
}

#[test]
fn every_family_is_a_deployment_that_binds_a_row_of_its_kind() {
    let shown = show(&catalogue());
    let missing = missing_families(&shown);
    assert!(
        missing.is_empty(),
        "examples/serving has no deployment that exists and binds a row of: {}",
        missing.join(", ")
    );
    // And each family's deployment is one the clean check above covered: it is
    // a deployment of the merged catalogue, under `deployments/`.
    for (_, kind) in FAMILIES {
        for (name, _) in served_by(&shown, kind) {
            assert!(
                catalogue().join("deployments").join(&name).join("deployment.yaml").is_file(),
                "{name} serves a `{kind}` row and is not a folder under deployments/"
            );
        }
    }
}

#[test]
fn language_is_served_on_two_engines() {
    let shown = show(&catalogue());
    let engines: BTreeSet<String> = served_by(&shown, "language")
        .into_iter()
        .flat_map(|(_, e)| e)
        .collect();
    assert!(
        engines.len() >= 2,
        "language is served on {engines:?}; the catalogue promises two engines"
    );
}

#[test]
fn each_family_is_told_apart_only_by_its_engine_record() {
    // The work each family's deployment runs is counted in a unit its own
    // engine record gives: nothing about the family is in the deployment's
    // group names. Every family's deployment writes the same top-level keys
    // out of one group, `deployment`.
    let shown = show(&catalogue());
    let allowed: BTreeSet<&str> = [
        "description", "cluster", "uses", "work", "pools", "keeps", "hand-offs", "route", "replicas",
        "changes", "promises", "expects", "decided",
    ]
    .into_iter()
    .collect();
    for (_, kind) in FAMILIES {
        for (name, _) in served_by(&shown, kind) {
            let d = &shown["deployments"][&name];
            for key in d.as_object().into_iter().flatten().map(|(k, _)| k.as_str()) {
                assert!(allowed.contains(key), "{name} writes `{key}`, which no deployment declares");
            }
        }
    }
}

#[test]
fn a_catalogue_with_only_language_deployments_is_caught() {
    // The mutation, made: keep only the language deployments.
    let copy = fresh("serving-languages-only");
    copy_tree(&catalogue(), &copy);
    let shown = show(&catalogue());
    let mut kept = BTreeSet::new();
    for (name, _) in served_by(&shown, "language") {
        kept.insert(name);
    }
    for entry in std::fs::read_dir(copy.join("deployments")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !kept.contains(&name) {
            std::fs::remove_dir_all(entry.path()).unwrap();
        }
    }
    let rows = std::fs::read_to_string(copy.join("catalog.yaml")).unwrap();
    let rows: String = rows
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.starts_with("deployment:") || kept.iter().any(|k| t == format!("deployment: {k}"))
        })
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(copy.join("catalog.yaml"), rows).unwrap();
    let _ = std::fs::remove_dir_all(copy.join("measurements"));
    std::fs::create_dir_all(copy.join("measurements")).unwrap();
    std::fs::copy(
        catalogue().join("measurements/chat-a.yaml"),
        copy.join("measurements/chat-a.yaml"),
    )
    .unwrap();

    let missing = missing_families(&show(&copy));
    assert_eq!(
        missing.len(),
        6,
        "with only the language deployments, six families are missing; found {missing:?}"
    );
    assert!(!missing.iter().any(|m| m.starts_with("language")));
}
