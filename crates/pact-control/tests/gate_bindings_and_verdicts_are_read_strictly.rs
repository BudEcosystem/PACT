//! The eval gate's host records are checked by `pact check`
//! (`pact_loader::serving::bindings`): a binding's digests read as digests
//! and one workspace is bound once; a verdict's key is well formed, its
//! digest is the digest of its parts (a part edited by hand is refused), its
//! results do not contradict, and it speaks only for bound workspaces. A
//! verdict the gate files itself checks clean.
//!
//! Mutation measured: not recomputing the key digest in `bindings::check`
//! fails `a_key_edited_by_hand_is_refused`; dropping the bound-workspace
//! test fails `a_verdict_for_a_workspace_nobody_binds_is_refused`; dropping
//! the binding digest test fails `a_binding_whose_digest_does_not_read_is_refused`.

mod gate_scene;
mod support;

use gate_scene::*;
use pact_loader::serving::bindings::{DOES_NOT_READ, NOT_BOUND, VERDICT_DOES_NOT_READ};

/// What `pact check` says of the gate tree with `changes`, and the gate
/// scene's key of r2 to write verdicts with.
fn said(changes: &[(&str, &str, &str)]) -> String {
    let dir = support::overlay(TREE, changes);
    support::checked(&dir).diags.render()
}

fn filed(results: &[(&str, bool, &[&str])], edit: impl Fn(String) -> String) -> String {
    let key = Scene::fp8().key();
    let text = edit(verdict_yaml(&key, "full", true, results));
    said(&[("verdicts/r2.yaml", "", &text)])
}

#[test]
fn a_verdict_the_gate_files_checks_clean() {
    let out = filed(&[("refund-desk", true, &[])], |t| t);
    assert!(!out.contains("error"), "{out}");
}

#[test]
fn a_key_edited_by_hand_is_refused() {
    let out = filed(&[("refund-desk", true, &[])], |t| t.replacen("refund-desk: \"sha256:5dec", "refund-desk: \"sha256:6dec", 1));
    assert!(out.contains(VERDICT_DOES_NOT_READ) && out.contains("a part was changed after the run"), "{out}");
    let out = filed(&[("refund-desk", true, &[])], |t| t.replacen("revision: \"sha256:", "revision: \"r2@sha256:", 1));
    assert!(out.contains(VERDICT_DOES_NOT_READ) && out.contains("does not read as `sha256:<deployment digest>@sha256:<lock digest>`"), "{out}");
}

#[test]
fn a_result_that_passed_and_failed_is_refused() {
    let out = filed(&[("refund-desk", true, &[])], |t| t.replace("    cases-run: 6\n", "    cases-run: 6\n    failed: [fraud-signal]\n"));
    assert!(out.contains(VERDICT_DOES_NOT_READ) && out.contains("passed and names failed cases"), "{out}");
}

#[test]
fn a_verdict_for_a_workspace_nobody_binds_is_refused() {
    let out = filed(&[("refund-desk", true, &[]), ("night-desk", true, &[])], |t| t);
    assert!(out.contains(NOT_BOUND) && out.contains("`night-desk`"), "{out}");
}

#[test]
fn a_binding_whose_digest_does_not_read_is_refused() {
    let out = said(&[(BINDING, "digest: \"sha256:06ce", "digest: \"sha256:06CE")]);
    assert!(out.contains(DOES_NOT_READ) && out.contains("does not read as a digest"), "{out}");
    let out = said(&[("bindings/again.yaml", "", &binding_yaml("refund-desk", &digest('1'), &["refund-desk"], "chat-model-b", None, &[]))]);
    assert!(out.contains(DOES_NOT_READ) && out.contains("both bind the workspace `refund-desk`"), "{out}");
}
