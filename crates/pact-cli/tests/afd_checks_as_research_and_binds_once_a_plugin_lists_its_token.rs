//! **Attention–FFN disaggregation checks as research, and binds once a plugin
//! lists its tokens** (docs/102 §5.4 (2), §14 row 6's acceptance; plan D8,
//! §4.7).
//!
//! `afd-split@1` is one heterogeneous unit: an attention member and a
//! feed-forward member handing activations to each other every layer. No
//! engine read for this catalogue offers it, so it is `status: research` and
//! requires `unit-members.attend`, `unit-members.ffn` and
//! `payloads.activations`. On `tests/trees/serving-step-loop` (laid over the
//! worked catalogue) its deployment `afd-one` runs on `step-engine`, which
//! lists none of them:
//!
//! - it **checks** — every rule holds of it — and what it waits for is said
//!   as notes (`serving/a-research-package-waits-for-a-token`, and the
//!   member names its own lines write as `serving/an-engine-that-cannot` at
//!   note severity), never as an error;
//! - it is **never bound**: a row it serves is noted, and a binding to a model
//!   only it serves is refused (`serving/a-binding-to-a-research-deployment`);
//! - once a plugin installed into the engine lists the three tokens at
//!   `plugin` exposure (`.laid-in/records/engine-plugins/attend-ffn.yaml`,
//!   laid in), the gate **lifts**: the row is bound like any other and the
//!   binding stands, with the package's `status:` still `research`;
//! - the same plugin with its tokens behind a developer flag lifts nothing.
//!
//! Mutation, measured: bind afd-split with no plugin record (the lay-in in
//! `lifted` dropped) and `a_plugin_that_lists_its_tokens_lifts_the_gate`
//! fails — the binding is refused and the row noted; making `research::gate`
//! lift on any listing fails `a_plugin_behind_a_developer_flag_lifts_nothing`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const TREE: &str = "serving-step-loop";
const PLUGIN: &str = "attend-ffn.yaml";
const WAITS: &str = "serving/a-research-package-waits-for-a-token";
const CANNOT: &str = "serving/an-engine-that-cannot";
const NEVER: &str = "serving/a-research-deployment-is-never-bound";
const BOUND: &str = "serving/a-binding-to-a-research-deployment";

/// The worked catalogue with the step-loop tree laid over it.
fn laid() -> PathBuf {
    let dst = fresh(TREE);
    copy_tree(&example(), &dst);
    copy_tree(&tree(TREE), &dst);
    dst
}

/// `moe-model-a` served only by `afd-one`, and a desk whose agent is bound
/// to it: what a binding made by mistake would look like.
fn served_and_bound(root: &Path) {
    let catalog = root.join("catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    let from = "      - runtime: token-engine-b\n        deployment: moe-pd\n";
    assert!(text.contains(from), "examples/serving/catalog.yaml drifted");
    std::fs::write(&catalog, text.replacen(from, "      - runtime: step-engine\n        deployment: afd-one\n", 1)).unwrap();
    std::fs::create_dir_all(root.join("bindings")).unwrap();
    std::fs::write(
        root.join("bindings/step-desk.yaml"),
        "workspace: step-desk\ndigest: \"sha256:0000000000000000000000000000000000000000000000000000000000000001\"\nbinds:\n  - {agent: writer, model: moe-model-a}\n",
    )
    .unwrap();
}

/// The plugin record laid into the copy, its exposure changed to `exposure`.
fn lay_plugin(root: &Path, exposure: &str) {
    let text = std::fs::read_to_string(tree(TREE).join(".laid-in/records/engine-plugins").join(PLUGIN)).unwrap();
    assert_eq!(text.matches("exposure: plugin").count(), 3, "the plugin lists three tokens at plugin exposure");
    let dir = root.join("records/engine-plugins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(PLUGIN), text.replace("exposure: plugin", &format!("exposure: {exposure}"))).unwrap();
}

/// The diagnostics about afd-split (by the words they carry), as `(severity, rule)`.
fn about_afd(out: &Outcome) -> Vec<(String, String)> {
    let mut said = Vec::new();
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
        if let Some(rule) = line.trim_start().strip_prefix("rule: ")
            && (block.contains("afd-split@1") || block.contains("afd-one"))
        {
            said.push((severity.clone(), rule.trim().to_string()));
        }
    }
    said
}

#[test]
fn the_afd_deployment_checks_as_research() {
    let root = laid();
    let out = check_with(&["--deny-warnings"], &root);
    assert!(out.ok, "a research deployment checks:\n{}", out.stdout);
    let afd = about_afd(&out);
    assert!(afd.iter().all(|(s, _)| s == "note"), "nothing but notes about afd-split:\n{}", out.stdout);
    assert_eq!(afd.iter().filter(|(_, r)| r == WAITS).count(), 3, "it waits for three tokens:\n{}", out.stdout);
    assert_eq!(afd.iter().filter(|(_, r)| r == CANNOT).count(), 2, "its two member names, as notes:\n{}", out.stdout);
    for token in ["'unit-members.attend'", "'unit-members.ffn'", "'payloads.activations'"] {
        assert!(out.stdout.contains(token), "{token}:\n{}", out.stdout);
    }
}

#[test]
fn it_is_never_bound_while_nothing_lists_its_tokens() {
    let root = laid();
    served_and_bound(&root);
    let out = check(&root);
    assert_refused(&out, BOUND);
    assert_eq!(out.count(BOUND), 1, "{}", out.stdout);
    assert_eq!(out.count(NEVER), 1, "the row is noted:\n{}", out.stdout);
    assert!(out.stdout.contains("whose gate waits for 'payloads.activations' on 'servers'"), "{}", out.stdout);
}

/// The gate lifts on the plugin, and nothing else changed: the package is
/// still `status: research`.
#[test]
fn a_plugin_that_lists_its_tokens_lifts_the_gate() {
    let root = laid();
    served_and_bound(&root);
    lay_plugin(&root, "plugin");
    let out = check_with(&["--deny-warnings"], &root);
    assert!(out.ok, "bound once the plugin lists its tokens:\n{}", out.stdout);
    assert_eq!(out.count(BOUND), 0, "{}", out.stdout);
    assert_eq!(out.count(NEVER), 0, "{}", out.stdout);
    assert!(about_afd(&out).is_empty(), "nothing is said of afd-split once its gate lifts:\n{}", out.stdout);
    let package = std::fs::read_to_string(root.join("packages/afd-split/1/package.yaml")).unwrap();
    assert!(package.contains("status: research"));
}

#[test]
fn a_plugin_behind_a_developer_flag_lifts_nothing() {
    let root = laid();
    served_and_bound(&root);
    lay_plugin(&root, "dev-flag");
    let out = check(&root);
    assert_refused(&out, BOUND);
    assert!(out.stdout.contains("listed only at exposure 'dev-flag'"), "{}", out.stdout);
    // Listed, if behind a flag, the members and the payload are no longer
    // missing: only the gate holds.
    assert_eq!(out.count(WAITS), 0, "{}", out.stdout);
}

/// The package alone, in the worked catalogue: its fixture illustrates the
/// shape and says nothing of what the package waits for.
#[test]
fn the_worked_catalogue_holds_the_package_and_says_nothing() {
    assert!(example().join("packages/afd-split/1/package.yaml").exists());
    assert_clean(&check_with(&["--deny-warnings"], example()));
}
