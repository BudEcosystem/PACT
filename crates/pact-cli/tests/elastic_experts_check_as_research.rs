//! **Elastic experts check as research** (docs/102 §5.4 (3), §14 row 6; plan
//! §4.7).
//!
//! `elastic-ep@1` spreads a pool's experts over the data-parallel members of
//! one unit and changes their count while the unit serves: its shape writes
//! the change `resize-unit` and its `requires:` names `verbs.resize-unit`.
//! It is a new package, `status: research` (`wide-ep@1` is released and never
//! changes). On `tests/trees/serving-step-loop` its deployment
//! `experts-elastic` runs on `step-engine`, which lists no such change:
//!
//! - the change its own line writes is said as a note (the rule
//!   `serving/an-engine-that-cannot` at note severity, naming the package),
//!   and the deployment checks;
//! - the same change written by a **released** package on the same engine
//!   stays an error: only what a research package's own lines wait for is
//!   downgraded;
//! - once `.laid-in/records/engine-plugins/elastic-experts.yaml` (a plugin
//!   listing `resize-unit` at `plugin` exposure) is laid in, nothing is said
//!   of it and a binding through it stands.
//!
//! Mutation, measured: `research::waiting` downgrading every capability
//! refusal written in any package's file (dropping its status and
//! `requires:` test) fails `a_released_package_that_writes_the_change_is_still_refused`;
//! `records.rs` not passing its refusals through `waiting` fails
//! `the_elastic_deployment_checks_with_a_note`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const TREE: &str = "serving-step-loop";
const CANNOT: &str = "serving/an-engine-that-cannot";
const BOUND: &str = "serving/a-binding-to-a-research-deployment";
const NEVER: &str = "serving/a-research-deployment-is-never-bound";

fn laid() -> PathBuf {
    let dst = fresh(TREE);
    copy_tree(&example(), &dst);
    copy_tree(&tree(TREE), &dst);
    dst
}

fn edit(root: &Path, file: &str, from: &str, to: &str) {
    let p = root.join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains(from), "{file} drifted: {from:?}");
    std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
}

/// Each diagnostic of `rule` as `(severity, the lines it printed)`.
fn said(out: &Outcome, rule: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut block = String::new();
    let mut severity = String::new();
    for line in out.stdout.lines() {
        for s in ["error", "warning", "note"] {
            if line.starts_with(&format!("{s}:")) {
                severity = s.to_string();
                block.clear();
            }
        }
        block.push_str(line);
        block.push('\n');
        if line.trim_start().strip_prefix("rule: ").is_some_and(|r| r.trim() == rule) {
            found.push((severity.clone(), block.clone()));
        }
    }
    found
}

#[test]
fn the_elastic_deployment_checks_with_a_note() {
    let root = laid();
    let out = check_with(&["--deny-warnings"], &root);
    assert!(out.ok, "{}", out.stdout);
    let resize: Vec<_> = said(&out, CANNOT).into_iter().filter(|(_, b)| b.contains("'resize-unit'")).collect();
    assert_eq!(resize.len(), 1, "{}", out.stdout);
    assert_eq!(resize[0].0, "note");
    assert!(resize[0].1.contains("'elastic-ep@1'"), "{}", resize[0].1);
    assert!(resize[0].1.contains("'verbs.resize-unit'"), "{}", resize[0].1);
}

#[test]
fn a_released_package_that_writes_the_change_is_still_refused() {
    let root = laid();
    // moe-pd uses wide-ep@1 (released), whose shape writes `resize-unit` too.
    edit(&root, "deployments/moe-pd/deployment.yaml", "  writers:\n    engine: token-engine-b", "  writers:\n    engine: step-engine");
    let out = check(&root);
    let resize: Vec<_> = said(&out, CANNOT).into_iter().filter(|(_, b)| b.contains("'resize-unit'") && b.contains("wide-ep")).collect();
    assert!(!resize.is_empty(), "{}", out.stdout);
    assert!(resize.iter().all(|(s, _)| s == "error"), "{}", out.stdout);
    assert!(!out.ok);
}

#[test]
fn a_plugin_that_lists_the_change_lifts_the_gate() {
    let root = laid();
    edit(&root, "catalog.yaml", "      - runtime: token-engine-b\n        deployment: moe-pd\n", "      - runtime: step-engine\n        deployment: experts-elastic\n");
    std::fs::create_dir_all(root.join("bindings")).unwrap();
    std::fs::write(
        root.join("bindings/step-desk.yaml"),
        "workspace: step-desk\ndigest: \"sha256:0000000000000000000000000000000000000000000000000000000000000001\"\nbinds:\n  - {agent: writer, model: moe-model-a}\n",
    )
    .unwrap();
    let shut = check(&root);
    assert_refused(&shut, BOUND);
    assert_eq!(shut.count(NEVER), 1, "{}", shut.stdout);
    std::fs::create_dir_all(root.join("records/engine-plugins")).unwrap();
    std::fs::copy(
        tree(TREE).join(".laid-in/records/engine-plugins/elastic-experts.yaml"),
        root.join("records/engine-plugins/elastic-experts.yaml"),
    )
    .unwrap();
    let lifted = check_with(&["--deny-warnings"], &root);
    assert!(lifted.ok, "{}", lifted.stdout);
    assert_eq!(lifted.count(BOUND), 0, "{}", lifted.stdout);
    assert_eq!(lifted.count(NEVER), 0, "{}", lifted.stdout);
    assert!(said(&lifted, CANNOT).iter().all(|(_, b)| !b.contains("'resize-unit'")), "{}", lifted.stdout);
}
