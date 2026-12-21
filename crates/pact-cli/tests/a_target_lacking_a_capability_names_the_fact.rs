//! **A target lacking a capability names the fact** (plan §9 "a target
//! lacking a capability", §11; docs/102 §6.3).
//!
//! The hole. "Cannot render" with nothing else is a dead end: the operator
//! cannot tell whether the deployment, the engine record or the target's
//! record is short, nor what to write. Every refusal a render gives —
//! whichever target, renderer or harness rule — says the fact that stopped
//! it, what was wanted, what is available, and the action that would let it
//! through, and is printed as a diagnostic under its rule.
//!
//! What is held, through `pact render`, for every deployment of the worked
//! catalogue (with the edge-case overlay) on every render-target record:
//! every refusal, of the mode chosen and of every mode tried before it, has a
//! non-empty `fact`, `wanted`, `available` and `action`, and a rule in the
//! `serving/` family; every render that refuses exits 1 and prints each rule
//! on stderr. The sweep must hold refusals from several rules, so it cannot
//! pass on a catalogue where nothing is refused.
//!
//! Mutation, measured (on a copy of the tree): a refusal built with an empty
//! fact
//! (`crates/pact-render/src/harness.rs`, the never-field `UNRENDERABLE`
//! refusal's fact replaced by `String::new()`) fails
//! `every_refusal_says_the_fact_what_was_wanted_what_is_there_and_what_to_do`.

mod render_support;
mod serving_support;

use std::collections::BTreeSet;

use render_support::*;

#[test]
fn every_refusal_says_the_fact_what_was_wanted_what_is_there_and_what_to_do() {
    let root = overlay();
    let mut wrong = Vec::new();
    let mut rules = BTreeSet::new();
    let mut count = 0;
    for r in sweep(&root) {
        for s in &r.said {
            for (when, f) in s.refusals.iter().map(|f| ("refused", f)).chain(s.why_not.iter().map(|f| ("why-not", f))) {
                count += 1;
                rules.insert(f.rule.clone());
                for (part, text) in [("fact", &f.fact), ("wanted", &f.wanted), ("available", &f.available), ("action", &f.action)] {
                    if text.trim().is_empty() {
                        wrong.push(format!("{} ({when}): {} has an empty {part}: {f:?}", r.label(), f.rule));
                    }
                }
                if !f.rule.starts_with("serving/") {
                    wrong.push(format!("{} ({when}): rule {:?} is not a serving rule", r.label(), f.rule));
                }
            }
            if !s.refusals.is_empty() {
                if r.code != 1 {
                    wrong.push(format!("{}: refused and exited {}", r.label(), r.code));
                }
                for f in &s.refusals {
                    if !r.stderr.contains(&f.rule) {
                        wrong.push(format!("{}: {} is not printed as a diagnostic", r.label(), f.rule));
                    }
                }
            }
        }
    }
    assert!(count > 20, "only {count} refusals in the whole sweep");
    assert!(rules.len() >= 2, "refusals of only {rules:?}: the sweep exercises too few rules");
    assert!(wrong.is_empty(), "{} refusal(s) that do not say enough:\n{}", wrong.len(), wrong.join("\n"));
}

/// A refusal names the catalogue's own name for what is missing: an engine
/// a target spells no backend for is named, by the engine's name.
#[test]
fn an_engine_a_target_spells_nothing_for_is_named() {
    let root = overlay();
    let mut named = 0;
    for t in targets(&root) {
        let r = render(&root, "two-engines-pd", &[t.as_str()]);
        named += r.refusals().filter(|f| f.fact.contains("'token-engine-c'")).count();
    }
    assert!(named > 0, "no target refused two-engines-pd naming the engine it has no spelling for");
}
