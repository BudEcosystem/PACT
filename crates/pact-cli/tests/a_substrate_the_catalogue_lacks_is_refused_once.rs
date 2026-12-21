//! **A substrate the catalogue lacks is refused once, where it is named.**
//!
//! A render target that starts engines in pods takes every pod slot from the
//! substrate record its `substrate:` names. A name with no record behind it —
//! the record deleted, or the name misspelled — used to pass `pact check` and
//! then refuse the render once per missing slot, each fix line pointing at
//! the target's own record. It is now refused by the checker, once, at the
//! `substrate:` line, naming the record that is missing.
//!
//! Mutation, measured: the `substrate:` loop of `check_names`
//! (`crates/pact-loader/src/serving/records.rs`) removed fails both tests.

mod serving_support;

use serving_support::{assert_refused, check, edited_example, render};

const RULE: &str = "serving/a-name-for-nothing";

#[test]
fn a_misspelled_substrate_is_refused_at_its_line() {
    let root = edited_example(&[("records/render-targets/lws.yaml", "substrate: kubernetes", "substrate: kubernets")]);
    let out = check(&root);
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'kubernets'") && out.stdout.contains("records/substrates/kubernets.yaml"), "{}", out.stdout);
    assert!(out.stdout.contains("render-targets/lws.yaml"), "it is refused where it is named:\n{}", out.stdout);
}

#[test]
fn a_deleted_substrate_is_refused_once_per_target_and_never_slot_by_slot() {
    let root = edited_example(&[]);
    std::fs::remove_file(std::path::Path::new(&root).join("records/substrates/kubernetes.yaml")).unwrap();
    let out = check(&root);
    assert_refused(&out, RULE);
    assert!(!out.stdout.contains("container-args"), "no refusal names a slot:\n{}", out.stdout);
    let run = render(format!("{root}/deployments/chat-a"), &["--target", "lws"]);
    assert_ne!(run.code, 0);
    let all = format!("{}{}", run.stdout, run.stderr);
    assert!(!all.contains("Add `container-args:`"), "the render does not send the author to the target's record:\n{all}");
}
