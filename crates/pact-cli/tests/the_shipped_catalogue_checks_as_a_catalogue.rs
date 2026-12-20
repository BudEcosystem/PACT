//! **A host's catalogue is the third kind `pact check` knows** (docs/101 §2).
//!
//! A folder whose top file is `catalog.yaml` — or that file itself — with no
//! workspace around it and no `workspace.yaml` or `agent.yaml` beside it, is
//! checked as a catalogue: its rows, and the deployments, engines and clusters
//! that serve them, in the one mode where those may be written.
//!
//! The hole, measured before: `pact check models/catalog.yaml` — the file
//! every workspace's model names are held to — answered
//! `loader/not-a-pact-folder`, so nothing could check the distribution's own
//! catalogue, or a host's, except from inside a workspace that would then
//! refuse its serving half.
//!
//! What must NOT change is just as much the rule: a workspace's own `models/`
//! is still part of the workspace, and a folder holding both `catalog.yaml`
//! and `workspace.yaml` is still the workspace it was (with the loader's own
//! refusal of the second self file).
//!
//! Mutation, measured: make `is_a_catalogue` in `main.rs` return `false` and
//! the first two tests fail with `loader/not-a-pact-folder`; drop its
//! `WORKSPACE_SELF_FILES` condition and `a_folder_that_is_also_a_workspace_stays_a_workspace`
//! fails, the folder now being told that `name` is not something a model
//! catalogue can have.

mod serving_support;

use serving_support::{assert_clean, check, fresh, pact, repo};

#[test]
fn the_shipped_catalogue_file_checks_clean() {
    let said = check(repo().join("models/catalog.yaml"));
    assert_clean(&said);
    assert!(said.stdout.contains("loaded cleanly"), "{}", said.stdout);
}

#[test]
fn the_shipped_catalogue_folder_checks_clean() {
    assert_clean(&check(repo().join("models")));
}

#[test]
fn a_catalogue_shows_as_its_merged_document() {
    let out = pact()
        .args(["show"])
        .arg(repo().join("tests/trees/serving-minimal"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(doc["deployments"]["chat-pd"]["pools"]["readers"].is_object());
    assert!(doc["clusters"]["site-a"]["devices"]["gpu-80g"].is_object());
    assert!(doc["engines"]["token-engine"]["work-kinds"]["read-input"].is_object());
}

#[test]
fn a_folder_that_is_also_a_workspace_stays_a_workspace() {
    let root = fresh("both");
    std::fs::create_dir_all(root.join("agents/hello")).unwrap();
    std::fs::write(root.join("workspace.yaml"), "name: a desk\n").unwrap();
    std::fs::write(
        root.join("agents/hello/agent.yaml"),
        "description: says hello\ninstructions: Say hello.\n",
    )
    .unwrap();
    std::fs::write(root.join("catalog.yaml"), "version: 1\nmodels: {}\n").unwrap();
    let said = check(&root);
    assert!(
        said.told.iter().any(|(_, r)| r == "loader/two-self-files"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("something a workspace can have"),
        "validated as a workspace, as before:\n{}",
        said.stdout
    );
    assert!(!said.stdout.contains("model catalogue can have"), "{}", said.stdout);
}

#[test]
fn a_workspaces_own_models_folder_is_part_of_the_workspace() {
    let root = fresh("ws-models");
    std::fs::create_dir_all(root.join("agents/hello")).unwrap();
    std::fs::create_dir_all(root.join("models")).unwrap();
    std::fs::write(root.join("workspace.yaml"), "name: a desk\n").unwrap();
    std::fs::write(
        root.join("agents/hello/agent.yaml"),
        "description: says hello\ninstructions: Say hello.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("models/catalog.yaml"),
        "version: 1\nmodels:\n  house-model:\n    served-by: [{runtime: r, endpoint: local, deployment: d}]\n",
    )
    .unwrap();
    // Asked about the folder, the answer is the workspace's: the line is
    // refused, because the workspace around it never names a machine.
    let said = check(root.join("models"));
    assert!(
        said.told.iter().any(|(_, r)| r == "schema/a-machine-in-the-tree"),
        "{}",
        said.stdout
    );
}
