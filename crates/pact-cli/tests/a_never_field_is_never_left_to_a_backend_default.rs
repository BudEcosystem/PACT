//! **A never field is never left to a backend default** (docs/102 §15 test
//! 13, §6.3; plan §5.4 rules 3 and 4).
//!
//! The hole. `unrendered-allowed: never` marks the fields whose absence can
//! change an answer, a tenancy boundary or a failure: `on-failure`,
//! `when-the-picker-is-down`, `kept-apart-by`, `in-flight`, `answers`,
//! `runs` and the rest. A target that has no place for one and leaves it out
//! serves its own default instead — a fallback to any member where the
//! deployment said refuse, a request retried where it said fail. And a field
//! the author did not write is the worst case: nobody looks for it.
//!
//! What is held, through `pact render`, for every deployment of the worked
//! catalogue (with the edge-case overlay) on every render-target record: each
//! never field of `pact compile`'s fields table — written, or absent and
//! carried in the table with its `absent-means` value — is read by the
//! target, carried by a piece the site runs, or refused; it is never only
//! `unrendered`. And PACT's own value of an absent never field is written by
//! some target somewhere (read), so the absent-means rows are not merely
//! refused everywhere.
//!
//! Mutation, measured (on a copy of the tree): the harness's refusal of a
//! never field a renderer lists as unrendered disabled
//! (`crates/pact-render/src/harness.rs`, the `UNRENDERABLE` loop over
//! `w.unrendered`) fails `every_never_field_is_read_carried_or_refused`,
//! naming each never field a target left out — `on-failure`,
//! `stale-at-most` and the rest.

mod render_support;
mod serving_support;

use render_support::*;

#[test]
fn every_never_field_is_read_carried_or_refused() {
    let root = overlay();
    let compiled: std::collections::BTreeMap<String, Compiled> =
        deployments(&root).into_iter().map(|d| (d.clone(), compile(&root, &d))).collect();
    let mut wrong = Vec::new();
    let (mut never, mut absent, mut absent_read) = (0, 0, 0);
    for r in sweep(&root) {
        for f in compiled[&r.deployment].fields.iter().filter(|f| f.never && !f.consumed) {
            never += 1;
            let cov = covers(f, &r);
            if f.origin == "absent-means" {
                absent += 1;
                if cov.iter().any(|c| matches!(c, Cover::Read(_))) {
                    absent_read += 1;
                }
            }
            let refused = cov.iter().any(|c| matches!(c, Cover::Refused(_)));
            let held = cov.iter().any(|c| matches!(c, Cover::Read(_) | Cover::Carried(..)));
            if cov.iter().any(|c| matches!(c, Cover::Unrendered(_))) && !refused {
                wrong.push(format!("{}: never field {} is listed unrendered and the render was not refused", r.label(), f.path));
            } else if !refused && !held {
                wrong.push(format!("{}: never field {} is neither read, carried nor refused: {cov:?}", r.label(), f.path));
            }
        }
    }
    assert!(never > 500, "only {never} never fields were held: the sweep read too little");
    assert!(absent > 50, "only {absent} absent never fields were held: the fields table lost its absent-means rows");
    assert!(absent_read > 0, "no target ever wrote PACT's own value of a never field the deployment left out");
    assert!(wrong.is_empty(), "never fields left to a backend default:\n{}", wrong.join("\n"));
}

/// A never field absent from the deployment is in the fields table with
/// PACT's value, so a renderer has a value to write.
#[test]
fn an_absent_never_field_is_in_the_table_with_its_absent_meaning() {
    let root = overlay();
    let c = compile(&root, "chat-a");
    let picker = c
        .fields
        .iter()
        .find(|f| f.path == "route.when-the-picker-is-down")
        .expect("route.when-the-picker-is-down is in chat-a's fields table though chat-a does not write it");
    assert!(picker.never);
    assert_eq!(picker.origin, "absent-means");
    assert!(!picker.value.is_null(), "it carries a value: {:?}", picker.value);
}
