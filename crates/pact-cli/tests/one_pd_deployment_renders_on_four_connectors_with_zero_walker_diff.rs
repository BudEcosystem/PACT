//! One pd-split deployment renders on four connectors with zero walker diff
//! (docs/102 §6.6, §15 test 6).
//!
//! `tests/trees/serving-connectors` (laid over a copy of `examples/serving`)
//! holds one `pd-split@2` deployment on an engine that lists no way of
//! handing its cache over, and four engine plugins, each adding one
//! `hand-off-protocol.kv/<connector>` entry read from an upstream project's
//! code (each entry's `source:` cites file and line). The test makes four
//! copies, keeps one plugin in each, names its entry in the deployment's one
//! `protocol:` line, and in each copy: the catalogue checks clean with
//! `--deny-warnings`, the deployment compiles with that entry on its cut
//! edge, renders on two targets, and walks with no refusal. The four walks
//! have the same hops, ids, pools, cadences, pairing and billing; they differ
//! only in the data of each hop's `protocol` dispatch (and in the revision,
//! which is the deployment's digest). Each dispatch member is one of the
//! dispatch kernel's three: no connector needed a fourth.
//!
//! Neither this file nor the walker names a connector: the plugins are read
//! off the tree's folder.
//!
//! Mutation, measured: giving each hop of a protocol dispatch an id that
//! carries its connector (`format!("{}/{connector}", step.id)` in
//! `walker/plan.rs`) fails `four_connectors_walk_the_same_hops`; planning
//! every two-pool hop as `local` (dropping the edge's protocol) fails it on
//! the dispatch kinds; resolving no entry from a plugin (`fill` reading the
//! engine record alone) fails the compile assertion.

mod serving_support;

use std::path::{Path, PathBuf};

use serde_json::Value;
use serving_support::*;

const TREE: &str = "serving-connectors";
const DEPLOYMENT: &str = "chat-pd-connectors";
/// The deployment names one entry on its hand-off: `protocol: <key>}`.
const WRITTEN: &str = "protocol: ";

/// A copy of `examples/serving` with `tests/trees/<tree>` laid over it.
fn laid(tree_name: &str) -> PathBuf {
    let dst = fresh(tree_name);
    copy_tree(&example(), &dst);
    copy_tree(&tree(tree_name), &dst);
    dst
}

/// The tree's plugins, each with the one `hand-off-protocol` key it adds.
fn plugins() -> Vec<(String, String)> {
    let dir = tree(TREE).join("records/engine-plugins");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(e.path()).unwrap();
            let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new(&file)).unwrap();
            let keys: Vec<String> = doc
                .get("tokens")
                .and_then(|t| t.get("hand-off-protocol"))
                .and_then(pact_doc::Node::as_map)
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            assert_eq!(keys.len(), 1, "{file} adds one way of handing over");
            (file, keys[0].clone())
        })
        .collect();
    out.sort();
    out
}

/// A copy with only `plugin` installed and its entry named.
fn one_connector(plugin: &str, key: &str) -> PathBuf {
    let root = laid(TREE);
    for e in std::fs::read_dir(root.join("records/engine-plugins")).unwrap().flatten() {
        if e.file_name().to_string_lossy() != plugin {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    let d = root.join("deployments").join(DEPLOYMENT).join("deployment.yaml");
    let text = std::fs::read_to_string(&d).unwrap();
    let at = text.find(WRITTEN).expect("the fixture names one entry") + WRITTEN.len();
    let end = at + text[at..].find('}').expect("written inside braces");
    std::fs::write(&d, format!("{}{key}{}", &text[..at], &text[end..])).unwrap();
    root
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The plan with what may differ between connectors taken out: the
/// revision, and every hop's protocol data but its kind.
fn structure(plan: &Value) -> Value {
    let mut v = plan.clone();
    v["revision"] = Value::Null;
    for h in v["hops"].as_array_mut().unwrap() {
        let kind = h["dispatch"]["kind"].clone();
        h["dispatch"] = serde_json::json!({ "kind": kind });
    }
    v
}

struct Walked {
    plan: Value,
    connector: String,
    member: String,
}

fn walk_one(plugin: &str, key: &str) -> Walked {
    let root = one_connector(plugin, key);
    let checked = check_with(&["--deny-warnings"], &root);
    assert_clean(&checked);
    let dir = root.join("deployments").join(DEPLOYMENT);

    let compiled = compile(&dir);
    assert!(compiled.ok(), "{plugin}: {}", compiled.stderr);
    let rd = compiled.json();
    let edge = rd["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["family"] == "cut")
        .unwrap_or_else(|| panic!("{plugin}: a cut edge"));
    let connector = key.split_once('/').unwrap().1;
    assert_eq!(edge["protocol"]["connector"], connector, "{plugin}: {edge}");
    assert_eq!(edge["protocol"]["plugin"], plugin.trim_end_matches(".yaml"), "{plugin}: the entry is the plugin's");

    let rendered = render(&dir, &["--target", "lws", "--target", "llm-d"]);
    assert!(rendered.ok(), "{plugin}: {}", rendered.stderr);
    assert_eq!(rendered.json()["targets"].as_array().map(Vec::len), Some(2));

    let walked = run_in(None, &["walk", &s(&dir), "--json"]);
    assert!(walked.ok(), "{plugin}: {}", walked.stderr);
    let plan = walked.json();
    assert_eq!(plan["refusals"], serde_json::json!([]), "{plugin}");
    let hop = &plan["hops"][0];
    assert_eq!(hop["dispatch"]["kind"], "protocol", "{plugin}: {hop}");
    Walked {
        connector: hop["dispatch"]["connector"].as_str().unwrap_or_default().to_string(),
        member: hop["dispatch"]["dispatch"].as_str().unwrap_or_default().to_string(),
        plan,
    }
}

#[test]
fn the_fixture_checks_clean_with_every_plugin_installed() {
    let root = laid(TREE);
    assert_clean(&check_with(&["--deny-warnings"], &root));
    assert_eq!(plugins().len(), 4, "four connectors");
}

#[test]
fn four_connectors_walk_the_same_hops() {
    let walks: Vec<Walked> = plugins().iter().map(|(p, k)| walk_one(p, k)).collect();
    assert_eq!(walks.len(), 4);
    let first = structure(&walks[0].plan);
    assert_eq!(first["hops"].as_array().map(Vec::len), Some(1), "pd-split walks one hop");
    for w in &walks[1..] {
        assert_eq!(structure(&w.plan), first, "{} walks other hops than {}", w.connector, walks[0].connector);
    }
    // Only the protocol data differs, and it does differ.
    let mut connectors: Vec<&str> = walks.iter().map(|w| w.connector.as_str()).collect();
    connectors.dedup();
    assert_eq!(connectors.len(), 4);
    let protocols: Vec<&Value> = walks.iter().map(|w| &w.plan["hops"][0]["dispatch"]).collect();
    for (i, a) in protocols.iter().enumerate() {
        for b in &protocols[i + 1..] {
            assert_ne!(a, b);
        }
    }
    // Every connector fits a member of the dispatch kernel: no growth.
    for w in &walks {
        assert!(pact_control::walker::Member::WORDS.contains(&w.member.as_str()), "{} is dispatched as '{}'", w.connector, w.member);
    }
}

/// pd-split@2 writes no `protocol:` ("the records resolve one both ends
/// list"), and an engine plugin may be what lists it (docs/102 §4.5). With
/// one plugin installed and the deployment's `hand-offs:` line taken out,
/// the hand-off resolves to that plugin's entry: the catalogue checks clean,
/// and the compiled cut edge carries the plugin's connector.
///
/// Mutation, measured: `tokens::protocol_of` reading the engine record alone
/// resolves no protocol and fails the compile assertion; `topology.rs`'s
/// `protocol_keys` reading the engine record alone refuses the catalogue
/// (`serving/engine-state-with-no-protocol`) and fails the check.
#[test]
fn a_plugin_entry_resolves_a_hand_off_that_writes_no_protocol() {
    for (plugin, key) in plugins() {
        let root = one_connector(&plugin, &key);
        let d = root.join("deployments").join(DEPLOYMENT).join("deployment.yaml");
        let text = std::fs::read_to_string(&d).unwrap();
        let line = format!("hand-offs:\n  kv: {{protocol: {key}}}\n");
        assert!(text.contains(&line), "{plugin}: the fixture names its entry on one line");
        std::fs::write(&d, text.replace(&line, "")).unwrap();
        assert_clean(&check_with(&["--deny-warnings"], root.as_path()));
        let compiled = compile(root.join("deployments").join(DEPLOYMENT));
        assert!(compiled.ok(), "{plugin}: {}", compiled.stderr);
        let rd = compiled.json();
        let edge = rd["edges"].as_array().unwrap().iter().find(|e| e["family"] == "cut").unwrap_or_else(|| panic!("{plugin}: a cut edge"));
        assert_eq!(edge["protocol"]["connector"], key.split_once('/').unwrap().1, "{plugin}: {edge}");
        assert_eq!(edge["protocol"]["plugin"], plugin.trim_end_matches(".yaml"), "{plugin}: {edge}");
    }
}
