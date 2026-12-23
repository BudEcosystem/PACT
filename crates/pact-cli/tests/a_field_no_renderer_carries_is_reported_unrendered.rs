//! **A field no renderer carries is reported unrendered** (docs/101 §12 test
//! 16; docs/102 §6.3; plan §5.4 rule 3).
//!
//! The hole. A best-effort field — one whose absence cannot change an
//! answer, a tenancy boundary or a failure — may be left out of a target's
//! objects. Left out in silence, the operator cannot tell "the target has no
//! place for it" from "the renderer forgot it", and doc 101 §6.6's report is
//! empty. So every best-effort field a target does not read, and no piece
//! carries, is listed `unrendered` with the reason, by the renderer or, when
//! no target of the set said anything of it, by the harness.
//!
//! What is held, through `pact render`: for the two worked language
//! deployments on every target the catalogue has a record for, each
//! best-effort field not consumed by the compiler, read, carried or refused
//! is listed unrendered with a reason; and the harness's own entry ("no
//! target in this set writes it") appears where a target says nothing of a
//! field, so the completion is seen working, not only the renderers' lists.
//! `pact render --to` writes the same list into `render.json`.
//!
//! Mutation, measured (on a copy of the tree): the harness made to skip
//! best-effort leftovers
//! (`crates/pact-render/src/harness.rs`, the `Unrendered { why: "no target in
//! this set writes it" }` push removed) fails
//! `a_best_effort_field_nobody_writes_is_listed_with_its_reason` (the
//! leftover fields have no entry, and no harness entry is found).

mod render_support;
mod serving_support;

use render_support::*;

#[test]
fn a_best_effort_field_nobody_writes_is_listed_with_its_reason() {
    let root = overlay();
    let mut wrong = Vec::new();
    let mut by_the_harness = 0;
    let mut listed = 0;
    for d in ["chat-a", "chat-b-pd"] {
        let c = compile(&root, d);
        for t in targets(&root) {
            let r = render(&root, d, &[t.as_str()]);
            let s = r.target(&t);
            for (path, why) in &s.unrendered {
                assert!(!why.trim().is_empty(), "{}: {path} is unrendered with no reason", r.label());
                listed += 1;
                if why == "no target in this set writes it" {
                    by_the_harness += 1;
                }
            }
            for f in c.fields.iter().filter(|f| !f.never && !f.consumed) {
                let cov = covers(f, &r);
                if cov.is_empty() {
                    wrong.push(format!("{}: {} is in no list at all", r.label(), f.path));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "best-effort fields dropped in silence:\n{}", wrong.join("\n"));
    assert!(listed > 0, "no target listed anything unrendered: the fixture no longer has a field nobody writes");
    assert!(
        by_the_harness > 0,
        "no field was completed by the harness: every target spoke for every field, so the harness's leftover rule went unseen"
    );
}

#[test]
fn the_unrendered_list_is_written_beside_the_objects() {
    let root = overlay();
    let t = targets(&root).into_iter().next().expect("a render-target record");
    let to = serving_support::fresh("unrendered-to");
    let dep = folder(&root, "chat-a");
    let to_s = to.to_string_lossy().into_owned();
    let run = serving_support::run_in(None, &["render", &dep, "--target", &t, "--to", &to_s]);
    let printed = render(&root, "chat-a", &[t.as_str()]);
    let text = std::fs::read_to_string(to.join("render.json")).unwrap_or_else(|e| panic!("{e}\n{}", run.stderr));
    let written: serde_json::Value = serde_json::from_str(&text).unwrap();
    let listed = |v: &serde_json::Value| -> Vec<String> {
        v["targets"][0]["unrendered"]
            .as_array()
            .map(|a| a.iter().filter_map(|u| u["path"].as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    assert_eq!(listed(&written), listed(&printed.json), "render.json carries the same unrendered list as stdout");
}
