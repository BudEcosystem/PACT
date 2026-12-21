//! docs/101 §4.11k: a response cache is a kept store of `kind: answers`,
//! with `mode` and `skips-when`. `found-by: same-request` is exact;
//! `found-by: similar-meaning` makes answers `approximate` (rule 15), and
//! §7.1's gate applies.
//!
//! On `chat-a` (one pool, `together`, running both works), whose engine
//! lists a cache of whole answers under `keeps:`:
//!
//! - a cache found by similar meaning, read by the pool (its `home`) and
//!   answered from, makes both works `approximate`; standing before the
//!   route (no pool reads it), it makes the work the route answers from
//!   `approximate`; the cause is said where a written class is refused;
//! - in `mode: off`, `shadow` or `writes` it answers nothing, and found by
//!   the same request it is exact: neither moves a class;
//! - `mode:` on a store that is not a cache of whole answers, and a cache of
//!   whole answers found neither way, are refused
//!   (`serving/an-answer-cache-that-does-not-read`);
//! - adding the cache to a running revision is gated full and dark.
//!
//! Mutation measured: dropping the `similar-meaning` cause from
//! `answers.rs` fails `a_cache_found_by_similar_meaning_makes_its_work_approximate`,
//! `a_cache_before_the_route_makes_the_answer_approximate` and
//! `adding_one_is_gated_dark`; answering from it in every mode fails
//! `a_cache_that_answers_nothing_or_answers_the_same_request_moves_no_class`;
//! dropping `answer_caches` from `answers::check` fails
//! `words_that_decide_nothing_are_refused`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use gate_scene::*;
use pact_control::gate::GateNeed;
use pact_loader::serving::answers::ANSWER_CACHE;

const ENGINE_KEEPS_ANSWERS: (&str, &str, &str) = (
    "engines/token-engine-a.yaml",
    "keeps:\n",
    "keeps:\n  answers:\n    source: the engine's manual, a cache of whole answers (illustrative)\n",
);

/// `chat-a` with a cache of whole answers `replies`, found by `found_by`,
/// in `mode` when given, read by `together` when `home`.
fn cache(found_by: Option<&str>, mode: Option<&str>, home: bool) -> String {
    let mut out = String::from("keeps:\n  replies:\n    kind: answers\n");
    if let Some(f) = found_by {
        out.push_str(&format!("    found-by: {f}\n"));
    }
    if let Some(m) = mode {
        out.push_str(&format!("    mode: {m}\n"));
    }
    if home {
        out.push_str("    home: together\n");
    }
    out.push_str("    skips-when: {temperature-above: 0.7, tools: yes}\n    tiers:\n      device: {medium: device, scope: unit}\nroute:\n");
    out
}

/// The classes `chat-a`'s works derive with `keeps` written, and what the
/// checker said.
fn classes(keeps: &str, more: &[(&str, &str, &str)]) -> (Vec<(String, String)>, pact_diag::Diagnostics) {
    let mut changes = vec![ENGINE_KEEPS_ANSWERS, (CHAT_A, "route:\n", keeps)];
    changes.extend_from_slice(more);
    let dir = support::overlay("", &changes);
    let c = support::checked(&dir);
    if c.diags.has_errors() {
        return (Vec::new(), c.diags);
    }
    let (rd, _) = support::compile(&c, "chat-a");
    (rd.works.iter().map(|w| (w.name.clone(), w.answers.clone())).collect(), c.diags)
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[test]
fn a_cache_found_by_similar_meaning_makes_its_work_approximate() {
    let (got, d) = classes(&cache(Some("similar-meaning"), Some("reads-and-writes"), true), &[]);
    assert!(!d.has_errors(), "{}", d.render());
    assert_eq!(got, pairs(&[("read-prompt", "approximate"), ("write-answer", "approximate")]));
    // A class written better than that is refused, naming the cache.
    let claim = cache(Some("similar-meaning"), None, true).replace("keeps:\n", "work:\n  write-answer: {answers: exact-up-to-numerics}\nkeeps:\n");
    let (_, d) = classes(&claim, &[]);
    let said = d.render();
    assert!(said.contains("serving/approximate-answers-unmarked") && said.contains("found by `similar-meaning`"), "{said}");
}

#[test]
fn a_cache_before_the_route_makes_the_answer_approximate() {
    let (got, d) = classes(&cache(Some("similar-meaning"), Some("reads"), false), &[]);
    assert!(!d.has_errors(), "{}", d.render());
    assert_eq!(got, pairs(&[("read-prompt", "exact-up-to-numerics"), ("write-answer", "approximate")]));
}

#[test]
fn a_cache_that_answers_nothing_or_answers_the_same_request_moves_no_class() {
    let plain = pairs(&[("read-prompt", "exact-up-to-numerics"), ("write-answer", "exact-up-to-numerics")]);
    for mode in ["off", "shadow", "writes"] {
        let (got, d) = classes(&cache(Some("similar-meaning"), Some(mode), true), &[]);
        assert!(!d.has_errors(), "{}", d.render());
        assert_eq!(got, plain, "mode: {mode}");
    }
    let (got, _) = classes(&cache(Some("same-request"), Some("reads-and-writes"), true), &[]);
    assert_eq!(got, plain);
}

#[test]
fn words_that_decide_nothing_are_refused() {
    // `mode:` on the conversation cache of chat-b-pd, which keeps `kv`.
    let (_, d) = classes(&cache(Some("same-request"), None, true), &[("deployments/chat-b-pd/deployment.yaml", "    forgets: {after: 60s}\n", "    forgets: {after: 60s}\n    mode: reads\n")]);
    let said = d.render();
    assert!(said.contains(ANSWER_CACHE) && said.contains("`conversations`") && said.contains("keeps `kv`"), "{said}");
    // A cache of whole answers found by a prefix, or found no way.
    for found in [Some("prefix"), None] {
        let (_, d) = classes(&cache(found, None, true), &[]);
        let said = d.render();
        assert!(said.contains(ANSWER_CACHE) && said.contains("neither `same-request`"), "{said}");
    }
}

#[test]
fn adding_one_is_gated_dark() {
    let bind = help_desk("chat-model-a", 4);
    let b = ("bindings/help-desk.yaml", "", bind.as_str());
    let keeps = cache(Some("similar-meaning"), Some("reads-and-writes"), true);
    let mut s = Scene::of("chat-a", &[b, ENGINE_KEEPS_ANSWERS], &[b, ENGINE_KEEPS_ANSWERS, (CHAT_A, "route:\n", &keeps)]);
    s.pass_running();
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Full, true), "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.starts_with("class-worsens: `write-answer` answers `exact-up-to-numerics`")), "{:#}", d.to_json());
}
