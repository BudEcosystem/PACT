//! **A workspace never names a machine** (docs/101 §2, §8.1; acceptance 1).
//!
//! The serving half of the catalogue — `served-by.deployment`, and the
//! `deployments:`, `engines:`, `clusters:` and other collections beside
//! `models:` — says how ONE host serves a model. An agent's tree that wrote any
//! of it would stop being portable between hosts by that one line, which is the
//! property every other part of the format is built to keep. So each of those
//! fields carries `host-only: yes`, and outside a host's catalogue the schema
//! refuses it with `schema/a-machine-in-the-tree`, at the key, and reads
//! nothing under it: one mistake, one message — a `deployments:` map full of
//! names that resolve to nothing is still ONE refusal, not one per name.
//!
//! The hole, measured before: the fields did not exist, so a workspace row
//! with `deployment: chat-pd` drew `schema/unknown-field` — a refusal that
//! said the line was misspelt and offered `description` as the fix — and once
//! the field was declared without the attribute, the same line drew
//! `schema/no-such-name` ("there is no such entry in `deployments:`"), whose
//! fix is to add a deployment to the workspace: the opposite of the rule.
//!
//! Mutation, measured: delete `host-only: yes` from `served-by.deployment` in
//! `spec/schema.yaml` and `a_deployment_line_on_a_workspace_row_is_refused_once`
//! and `the_same_line_in_workspace_yaml_is_refused_once` fail, each getting
//! `schema/no-such-name` instead. Delete it from `catalog.deployments` and the
//! two `deployments:` cases fail, each with three `schema/no-such-name` from
//! inside the map (the cluster, the engine, the work) and no
//! `schema/a-machine-in-the-tree` at all.

mod serving_support;

use serving_support::{Outcome, assert_clean, check, fresh, tree};

const MACHINE: &str = "schema/a-machine-in-the-tree";

const AGENT: &str = "description: says hello\ninstructions: Say hello.\nmodel: house-model\n";

const ROW: &str = "\
version: 1
models:
  house-model:
    description: a model this machine serves
    served-by:
      - runtime: local-runtime
        endpoint: local
    capabilities:
      context-window: {value: \"8192\", provenance: {source: the model card}}
";

/// A small workspace with one agent, whose own catalogue is `catalogue` —
/// written in `models/catalog.yaml`, or inline under `models:` in
/// `workspace.yaml` when `inline` is set.
fn workspace(catalogue: &str, inline: bool) -> std::path::PathBuf {
    let root = fresh("agent-tree");
    std::fs::create_dir_all(root.join("agents/hello")).unwrap();
    std::fs::write(root.join("agents/hello/agent.yaml"), AGENT).unwrap();
    if inline {
        let indented: String = catalogue.lines().map(|l| format!("  {l}\n")).collect();
        std::fs::write(
            root.join("workspace.yaml"),
            format!("name: a desk\nmodels:\n{indented}"),
        )
        .unwrap();
    } else {
        std::fs::write(root.join("workspace.yaml"), "name: a desk\n").unwrap();
        std::fs::create_dir_all(root.join("models")).unwrap();
        std::fs::write(root.join("models/catalog.yaml"), catalogue).unwrap();
    }
    root
}

/// The refusal arrives once, and nothing else is said about the line.
fn refused_once(said: &Outcome) {
    assert!(!said.ok, "the check passed:\n{}", said.stdout);
    assert_eq!(
        said.count(MACHINE),
        1,
        "exactly one {MACHINE}:\n{}",
        said.stdout
    );
    assert_eq!(
        said.count("schema/no-such-name"),
        0,
        "nothing under the refused line is read:\n{}",
        said.stdout
    );
    assert_eq!(
        said.told.len(),
        1,
        "one mistake, one message:\n{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("a workspace never names a machine"),
        "{}",
        said.stdout
    );
}

const WITH_DEPLOYMENT: &str = "        endpoint: local\n        deployment: chat-pd\n";

const DEPLOYMENTS: &str = "\
deployments:
  chat-pd:
    cluster: nowhere
    work: {read-input: {kind: read-input}}
    pools: {readers: {engine: no-engine, runs: [nothing-at-all]}}
    route: {starts-at: read-input}
";

#[test]
fn the_workspace_without_the_line_is_clean() {
    // POSITIVE CONTROL: the refusals below are about the one line they add.
    assert_clean(&check(workspace(ROW, false)));
    assert_clean(&check(workspace(ROW, true)));
}

#[test]
fn a_deployment_line_on_a_workspace_row_is_refused_once() {
    let row = ROW.replace("        endpoint: local\n", WITH_DEPLOYMENT);
    refused_once(&check(workspace(&row, false)));
}

#[test]
fn a_deployments_map_in_a_workspace_catalogue_is_refused_once() {
    refused_once(&check(workspace(&format!("{ROW}{DEPLOYMENTS}"), false)));
}

#[test]
fn the_same_line_in_workspace_yaml_is_refused_once() {
    let row = ROW.replace("        endpoint: local\n", WITH_DEPLOYMENT);
    refused_once(&check(workspace(&row, true)));
}

#[test]
fn a_deployments_map_in_workspace_yaml_is_refused_once() {
    refused_once(&check(workspace(&format!("{ROW}{DEPLOYMENTS}"), true)));
}

#[test]
fn the_same_lines_in_a_hosts_catalogue_check_clean() {
    // The other half of the rule: in a host's catalogue the same fields are
    // exactly what is wanted.
    assert_clean(&check(tree("serving-minimal")));
}
