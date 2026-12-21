//! **`pact bundle`, as a command** (plan §3.7): misuse exits 2 with one
//! diagnostic and nothing on stdout; `--json` prints one document,
//! `{manifest, verified, refusals}`, and nothing else; and a bundle is built
//! and verified with nothing fetched — only the folders named are read and
//! written.
//!
//! Mutations, measured (each made in `crates/pact-cli/src/serving/bundle.rs`,
//! seen to fail the test named, and undone):
//! - the check that `--from` is a folder removed (the command goes on to
//!   load and refuse, exit 1, instead of saying it was misused):
//!   `misuse_is_one_diagnostic_and_exit_two`;
//! - `--json` also printing the text line: `json_is_one_document_and_nothing_else`;
//! - `verified` written `true` whatever was refused:
//!   `json_is_one_document_and_nothing_else`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn locked_edge() -> PathBuf {
    let dst = fresh("bundle-cli");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-airgap"), &dst);
    // The edge desk is bound to the box: `chat-model-a`'s row names it.
    let catalog = dst.join("catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    std::fs::write(
        &catalog,
        text.replacen("        deployment: chat-a\n", "        deployment: chat-a\n      - runtime: offline-engine\n        deployment: edge-chat\n", 1),
    )
    .unwrap();
    let r = run_in(None, &["check", "--lock", &s(&dst.join("deployments/edge-chat"))]);
    assert!(r.ok(), "{}\n{}", r.stdout, r.stderr);
    dst
}

fn misused(args: &[&str], rule: &str) {
    let r = run_in(None, args);
    assert_eq!(r.code, 2, "{args:?}\n{}", r.stderr);
    assert_eq!((r.told.len(), r.count(rule)), (1, 1), "{args:?}\n{}", r.stderr);
    assert!(r.stdout.is_empty(), "{args:?} printed {}", r.stdout);
}

#[test]
fn misuse_is_one_diagnostic_and_exit_two() {
    let edge = locked_edge();
    let d = s(&edge.join("deployments/edge-chat"));
    let from = s(&tree("serving-airgap").join(".artefacts"));
    misused(&["bundle", &d], "cli/bundle-needs-from-and-to");
    misused(&["bundle", &d, "--from", &from], "cli/bundle-needs-from-and-to");
    misused(&["bundle", &d, "--from", "no-such-folder", "--to", &s(&fresh("bundle-out"))], "cli/bundle-needs-from-and-to");
    misused(&["bundle", &s(&edge), "--from", &from, "--to", &s(&fresh("bundle-out"))], "cli/not-a-deployment");
    misused(&["bundle", "no-such-bundle", "--verify"], "cli/not-a-bundle");
}

#[test]
fn json_is_one_document_and_nothing_else() {
    let edge = locked_edge();
    let out = fresh("bundle-out");
    let d = s(&edge.join("deployments/edge-chat"));
    let from = s(&tree("serving-airgap").join(".artefacts"));
    let built = run_json(&["bundle", &d, "--from", &from, "--to", &s(&out)]);
    assert_eq!(built["verified"], true, "{built:#}");
    assert_eq!(built.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), ["manifest", "verified", "refusals"]);
    assert_eq!(built["manifest"]["artefacts"].as_array().unwrap().len(), 6);

    // The written manifest is what was printed.
    let written: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(out.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(written, built["manifest"]);

    // A bundle with a manifest that does not read: refused, verified false.
    std::fs::write(out.join("manifest.json"), "{\"deployment\": \"edge-chat\"}").unwrap();
    let r = run_in(None, &["bundle", &s(&out), "--verify", "--json"]);
    assert_eq!(r.code, 1);
    let v = r.json();
    assert_eq!((v["verified"].as_bool(), v["manifest"].is_null()), (Some(false), true), "{v:#}");
    assert_eq!(v["refusals"][0]["rule"], "cli/a-bundle-manifest-that-does-not-read");
}
