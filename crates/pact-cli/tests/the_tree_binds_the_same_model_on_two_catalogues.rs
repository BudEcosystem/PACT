//! **One agent tree, two hosts, one digest** (docs/101 §2, acceptance 2).
//!
//! An agent's tree binds a MODEL. How a host serves that model — its
//! deployments, engines, clusters — is the host's catalogue, a separate tree
//! with its own digest that is never folded into a workspace's. So the same
//! refund desk binds the same model on the shop-floor box and on the rack:
//! `pact discover` reports one digest for the workspace whichever host's
//! catalogue sits beside it, or none, and `pact check <catalogue>` reads the
//! catalogue alone, never a workspace beside it.
//!
//! The hole this holds: a catalogue folder is found by `pact check` beside
//! workspaces, in the same parent. A loader that swept a sibling catalogue
//! into the workspace (or the other way round) would make the agent's
//! identity depend on which host it was copied to.
//!
//! Mutation: fold the catalogue into the workspace — modelled here by moving
//! a host's row into the workspace's own `models/catalog.yaml` —
//! changes the digest; `a_row_written_inside_the_tree_does_change_its_digest`
//! holds that the comparison can fail at all. The code mutation (folding the
//! sibling catalogue's digest into `pact discover`'s, in `main.rs`) lives in a
//! file this slice does not own and was not run; see the slice's notes.

mod serving_support;

use std::path::Path;

use serving_support::{assert_clean, check_with, copy_tree, fresh, pact, tree};

const DESK: &str = "serving-in-a-workspace";

/// The digest `pact discover` reports for the one workspace under `path`.
fn digest(path: &Path) -> String {
    let out = pact().arg("discover").arg(path).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let found: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let inventories = found.as_array().expect("a list of inventories");
    assert_eq!(
        inventories.len(),
        1,
        "only the workspace is an inventory; a catalogue is not one:\n{found}"
    );
    inventories[0]["digest"].as_str().unwrap().to_string()
}

/// A parent folder holding the desk and, beside it, the host's catalogue
/// `host` (a fixture tree), or none.
fn side_by_side(label: &str, host: Option<&str>) -> std::path::PathBuf {
    let parent = fresh(label);
    copy_tree(&tree(DESK), &parent.join("desk"));
    if let Some(host) = host {
        copy_tree(&tree(host), &parent.join("host"));
    }
    parent
}

#[test]
fn the_workspace_digest_is_the_same_beside_either_catalogue() {
    let parent = side_by_side("two-hosts", None);
    let alone = digest(&parent.join("desk"));
    let whole = digest(&parent);

    copy_tree(&tree("serving-minimal"), &parent.join("host"));
    let beside_minimal = (digest(&parent.join("desk")), digest(&parent));

    let _ = std::fs::remove_dir_all(parent.join("host"));
    copy_tree(&tree("serving-rows"), &parent.join("host"));
    let beside_rows = (digest(&parent.join("desk")), digest(&parent));

    assert_eq!(alone, whole);
    assert_eq!(beside_minimal, (alone.clone(), alone.clone()));
    assert_eq!(beside_rows, (alone.clone(), alone));
}

#[test]
fn a_row_written_inside_the_tree_does_change_its_digest() {
    // The comparison above is not vacuous: a row that IS part of the tree is
    // part of its digest.
    let parent = side_by_side("inside", None);
    let before = digest(&parent.join("desk"));
    let catalogue = parent.join("desk/models/catalog.yaml");
    let text = std::fs::read_to_string(&catalogue).unwrap();
    std::fs::write(
        &catalogue,
        format!(
            "{text}  second-model:\n    description: a second model\n    served-by:\n      - \
             runtime: local-runtime\n        endpoint: local\n"
        ),
    )
    .unwrap();
    assert_ne!(before, digest(&parent.join("desk")));
}

#[test]
fn checking_a_catalogue_never_reads_the_workspace_beside_it() {
    let parent = side_by_side("host-alone", Some("serving-rows"));
    let alone = check_with(&["--deny-warnings"], tree("serving-rows"));
    // Break the desk beyond loading: the catalogue beside it does not notice.
    std::fs::write(parent.join("desk/agents/hello/agent.yaml"), "description: [unclosed\n").unwrap();
    let beside = check_with(&["--deny-warnings"], parent.join("host"));
    assert_clean(&beside);
    assert!(!beside.stdout.contains("desk"), "{}", beside.stdout);
    let settings = |s: &str| s.split('(').nth(1).map(str::to_string);
    assert_eq!(settings(&alone.stdout), settings(&beside.stdout), "the same catalogue, the same count");
}
