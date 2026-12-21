//! **pd-split renders natively on Dynamo and AIBrix** (plan §11; docs/102
//! §9.1, §9.2; §14 phase 2).
//!
//! The hole. Both targets have prompt-reading and answer-writing workers as
//! first-class roles and their own transfer between them. A renderer that
//! cannot place one of the two pools would still find a mode that renders —
//! a staged graph with the walker between them — and the deployment would
//! lose the target's own pairing without anyone choosing to.
//!
//! What is held, through `pact render`: `chat-b-pd` (pd-split@2 with
//! kv-tiers@1) renders on each of the two records with exit 0, no refusal,
//! mode `native` and no earlier mode tried, and both pools are in the
//! objects.
//!
//! Mutation, measured (on a copy of the tree): the `decode` work kind
//! spelled out of the Dynamo record
//! (`examples/serving/records/render-targets/dynamo.yaml`,
//! `spellings.work-kinds.decode` removed) makes Dynamo's native mode refuse
//! the writing pool and fall back to staged:
//! `chat_b_pd_is_native_on_both` fails on mode. The test below does exactly
//! that to a copy, so the mutation is held every run.

mod render_support;
mod serving_support;

use render_support::*;

const TARGETS: [&str; 2] = ["dynamo", "aibrix"];

#[test]
fn chat_b_pd_is_native_on_both() {
    let root = overlay();
    for name in TARGETS {
        let t = target(&root, name);
        let r = render(&root, "chat-b-pd", &[t.as_str()]);
        let s = r.target(&t);
        assert!(r.ok() && s.refusals.is_empty(), "{}: {:?}\n{}", r.label(), s.refusals, r.stderr);
        assert_eq!(s.mode, "native", "{}: {:?}", r.label(), s.why_not);
        assert!(s.why_not.is_empty(), "{}: native was not the first mode tried: {:?}", r.label(), s.why_not);
        let text = s.objects_text();
        for pool in ["readers", "writers"] {
            assert!(text.contains(pool), "{}: pool {pool} is in no object", r.label());
        }
    }
}

/// The same deployment, with a work kind the record no longer spells, is
/// not native on that target: the fact is named and the mode moves.
#[test]
fn a_kind_the_record_does_not_spell_is_not_native() {
    let root = overlay();
    let name = target(&root, TARGETS[0]);
    let text = record_text(&root, &name);
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("decode:") && l.contains('{'))
        .unwrap_or_else(|| panic!("the {name} record spells the decode kind on one line"))
        .to_string();
    let copy = overlay_edited(&[(&format!("records/render-targets/{name}.yaml"), &format!("{line}\n"), "")]);
    let r = render(&copy, "chat-b-pd", &[name.as_str()]);
    let s = r.target(&name);
    assert_ne!(s.mode, "native", "{}: still native with no spelling for decode", r.label());
    assert!(
        s.why_not.iter().any(|f| f.fact.contains("'decode'")),
        "{}: native's refusal names the kind: {:?}",
        r.label(),
        s.why_not
    );
}
