//! `pact publish <DEPLOYMENT> [--json]` (plan §3.7, docs/101 §5.2): compile
//! the deployment (a problem in its inputs, or a stale lock, refuses it),
//! publish its rows, and print them — as a patch for the host's
//! `catalog.yaml` and the cost to serve as a report, or with `--json` as
//! one document. Exit 1 when a figure is refused, 2 when the command is
//! misused. On `tests/trees/serving-figures` over `examples/serving`; every
//! figure is illustrative.
//!
//! Mutation, measured: resolving the deployment directly when
//! `serving::compile_one` refuses it (so a stale lock no longer refuses)
//! fails `a_stale_lock_refuses_publishing`.

mod serving_support;

use serving_support::*;

fn figures_tree() -> String {
    let dst = fresh("publish");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-figures"), &dst);
    dst.to_string_lossy().into_owned()
}

#[test]
fn text_is_a_row_patch_that_reads_back_and_a_cost_report() {
    let root = figures_tree();
    let r = run_in(None, &["publish", &format!("{root}/deployments/chat-b-pd")]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.stdout.starts_with("# What deployment 'chat-b-pd' publishes"), "{}", r.stdout);
    assert!(r.stdout.contains("# cost to serve — a report, never the price callers are charged"));
    let doc = pact_doc::parse_yaml(&r.stdout, camino::Utf8Path::new("patch.yaml")).unwrap();
    let row = doc.get("models").and_then(|m| m.get("chat-model-b")).expect("a row for chat-model-b");
    assert_eq!(
        row.get("speed").and_then(|s| s.get("first-words-within")).and_then(|f| f.get("value")).and_then(pact_doc::Node::as_str),
        Some("440ms")
    );
    assert!(doc.get("cost-to-serve").is_some());
}

#[test]
fn json_is_one_document() {
    let root = figures_tree();
    let v = run_json(&["publish", &format!("{root}/deployments/chat-b-pd")]);
    assert_eq!(v["deployment"], "chat-b-pd");
    assert_eq!(v["revision"].as_str().map(str::len), Some(12));
    assert_eq!(v["rows"].as_array().map(Vec::len), Some(1));
    let keys: Vec<&String> = v["rows"][0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["model", "served-by", "capabilities", "speed", "cost", "cost-to-serve", "unknown", "unknown-because", "refusals"]);
}

#[test]
fn the_same_deployment_publishes_the_same_bytes() {
    let root = figures_tree();
    let path = format!("{root}/deployments/chat-b-pd");
    let a = run_in(None, &["publish", &path, "--json"]);
    let b = run_in(None, &["publish", &path, "--json"]);
    assert_eq!(a.stdout, b.stdout);
}

#[test]
fn a_stale_lock_refuses_publishing() {
    let root = figures_tree();
    let path = format!("{root}/deployments/chat-b-pd");
    let locked = run_in(None, &["check", "--lock", &path]);
    assert_eq!(locked.code, 0, "{}{}", locked.stdout, locked.stderr);
    let file = format!("{path}/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("per-second: 20,", "per-second: 21,", 1)).unwrap();
    let r = run_in(None, &["publish", &path, "--json"]);
    assert_eq!(r.code, 1, "{}{}", r.stdout, r.stderr);
    assert!(r.stdout.is_empty(), "{}", r.stdout);
}

#[test]
fn a_catalogue_is_not_a_deployment() {
    let r = run_in(None, &["publish", "examples/serving", "--json"]);
    assert_eq!(r.code, 2, "{}", r.stderr);
    assert_eq!(r.count("cli/not-a-deployment"), 1, "{}", r.stderr);
    assert!(r.stdout.is_empty());
}

/// A deployment with no measurement publishes what it can from its own
/// files, and every figure nobody measured is unknown.
#[test]
fn an_unmeasured_deployment_publishes_only_what_it_says() {
    let r = run_in(None, &["publish", "examples/serving/deployments/speak", "--json"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let row = &r.json()["rows"][0];
    let unknown: Vec<&str> = row["unknown"].as_array().unwrap().iter().filter_map(|u| u.as_str()).collect();
    assert!(unknown.contains(&"speed.first-words-within") && unknown.contains(&"cost-to-serve"), "{unknown:?}");
}
