//! The walker plans the run-time rule slots (docs/102 §5.4 (9), (10), §6.8,
//! §12 price 4): a fork's width from a number, a setting or a `let`; its
//! warm-up; each `let` as one stage-contract call to an operator pool, before
//! the fork when the warm-up is 0 and after it otherwise; the stop rule as a
//! request setting set from a `let` on the attempts that follow; a join's
//! `until`, reading the contract's `decided` flag; and what each attempt
//! reports. Nothing is computed: a `let` value is passed on as it is.
//!
//! Fixture: `tests/trees/serving-pushdown` (standalone), its four
//! deployments.
//!
//! Mutation, measured (three at once, each failing its own test): planning
//! every `let` after the warm-up fails
//! `a_width_allocator_asks_before_the_fork_and_the_width_is_its_answer`;
//! reporting `tokens` per attempt whatever the steps bill fails
//! `an_attempt_reports_its_tokens_only_where_a_step_inside_the_fork_bills_them`;
//! dropping `decided_from` fails `votes_fork_three_and_join_until_decided`.
//! Not run, held by their assertions: the stop rule's pointer unread from
//! the plugin (`a_confidence_threshold_…`), a `kinds` without the new words
//! (`the_route_kinds_name_the_new_slots`).

mod support;

use pact_control::walker::{self, Count, DispatchPlan, ForkPlan, JoinPlan, StopValue, WalkPlan, fork};
use pact_loader::serving::Checked;
use support::*;

fn utf8_path(p: std::path::PathBuf) -> camino::Utf8PathBuf {
    camino::Utf8PathBuf::from_path_buf(p).expect("a UTF-8 path")
}

fn tree() -> Checked {
    let c = checked(&utf8_path(repo().join("tests/trees/serving-pushdown")));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn walk(c: &Checked, deployment: &str) -> WalkPlan {
    let (rd, _) = compile(c, deployment);
    let mut plan = walker::plan::plan_with(&rd, &walker::plan::scorers(&c.catalogue(), &rd));
    fork::name_settings(&mut plan, &c.catalogue(), &rd);
    assert!(plan.refusals.is_empty(), "{:?}", plan.refusals);
    plan
}

fn the_fork(p: &WalkPlan) -> &ForkPlan {
    let forks: Vec<&ForkPlan> = p.hops.iter().filter_map(|h| h.fork.as_ref()).collect();
    assert_eq!(forks.len(), 1, "{forks:?}");
    forks[0]
}

fn joins(p: &WalkPlan) -> Vec<&JoinPlan> {
    p.hops.iter().filter_map(|h| h.join.as_ref()).collect()
}

#[test]
fn votes_fork_three_and_join_until_decided() {
    let c = tree();
    let p = walk(&c, "votes");
    let f = the_fork(&p);
    assert_eq!(f.work, "attempt");
    assert_eq!(f.width, Count::Literal(3));
    assert_eq!(f.warmup, Count::Literal(0));
    assert_eq!(f.shares.as_deref(), Some("prefix"));
    assert!(f.lets.is_empty() && f.cancel.is_none());
    let j = joins(&p);
    assert_eq!(j.len(), 1);
    assert_eq!(j[0].until, "all-or-decided");
    assert_eq!(j[0].decided_from.as_deref(), Some("/pact/stage/decided"));
    // Printed only where there is one: the other hops carry neither.
    let json = p.to_json();
    let hops = json["hops"].as_array().unwrap();
    assert_eq!(hops.iter().filter(|h| h.get("fork").is_some()).count(), 1);
    assert_eq!(hops.iter().filter(|h| h.get("join").is_some()).count(), 1);
    assert!(json.get("mirrors").is_none());
}

#[test]
fn a_confidence_threshold_is_asked_after_the_warmup_and_sets_the_stop_on_what_follows() {
    let c = tree();
    let p = walk(&c, "confidence-threshold");
    let f = the_fork(&p);
    assert_eq!(f.width, Count::Literal(8));
    assert_eq!(f.warmup, Count::Literal(2));
    assert_eq!(f.lets.len(), 1);
    let l = &f.lets[0];
    assert_eq!((l.name.as_str(), l.work.as_str(), l.when.as_str()), ("s", "threshold", fork::AFTER_THE_WARMUP));
    assert_eq!(l.pools, ["gauge"]);
    assert!(matches!(l.call, DispatchPlan::StageContract { .. }), "{:?}", l.call);
    assert_eq!(l.value_from, "/pact/stage/token");
    let stop = f.cancel.as_ref().expect("the stop rule");
    assert_eq!(stop.setting, "stop.confidence-below");
    assert_eq!(stop.value, StopValue::Let("s".into()));
    assert_eq!(stop.on, fork::THE_ATTEMPTS_THAT_FOLLOW);
    assert_eq!(stop.pools, ["writers"]);
    // The engine's own key, from the plugin's record.
    assert_eq!(stop.pointer.as_deref(), Some("/stop/confidence_below"));
    assert!(joins(&p).iter().all(|j| j.until == "all" && j.decided_from.is_none()));
}

#[test]
fn a_width_allocator_asks_before_the_fork_and_the_width_is_its_answer() {
    let c = tree();
    let p = walk(&c, "width-allocator");
    let f = the_fork(&p);
    assert_eq!(f.width, Count::Let("w".into()));
    assert_eq!(f.warmup, Count::Literal(0));
    let l = &f.lets[0];
    assert_eq!((l.name.as_str(), l.work.as_str(), l.when.as_str()), ("w", "allocate", fork::BEFORE_THE_FORK));
    assert_eq!(l.pools, ["allocator"]);
    // The width is the answer's name, never a number the walker worked out.
    assert_eq!(p.to_json()["hops"].as_array().unwrap().iter().find_map(|h| h.get("fork")).unwrap()["width"], serde_json::json!({"let": "w"}));
}

#[test]
fn an_attempt_reports_its_tokens_only_where_a_step_inside_the_fork_bills_them() {
    let c = tree();
    for d in ["votes", "confidence-threshold", "width-allocator"] {
        assert_eq!(the_fork(&walk(&c, d)).per_attempt, ["attempts", "cost", "time", "tokens"], "{d}");
    }
    // served-vote with each attempt's completion billed by no step.
    let root = copy_of_tree(&[(
        "packages/served-vote/1/package.yaml",
        "      - {from: attempt, to: extract, bills: completion}\n",
        "      - {from: attempt, to: extract, bills: none}\n",
    )]);
    let c = checked(&root);
    let (rd, _) = compile(&c, "votes");
    let p = walker::plan::plan(&rd);
    assert_eq!(the_fork(&p).per_attempt, ["attempts", "time"]);
}

#[test]
fn the_route_kinds_name_the_new_slots() {
    let c = tree();
    let (rd, _) = compile(&c, "confidence-threshold");
    let kinds = walker::plan::kinds(&rd);
    for k in ["fork", "width", "join", "until", "let", "warmup", "cancel"] {
        assert!(kinds.contains(k), "{k}: {kinds:?}");
    }
    let (rd, _) = compile(&c, "extraction");
    let kinds = walker::plan::kinds(&rd);
    assert!(!kinds.contains("let") && !kinds.contains("fork"), "{kinds:?}");
}

/// A copy of the pushdown tree with `changes`, its package pins moved to the
/// packages as changed (the test measures the change, not the pin).
fn copy_of_tree(changes: &[(&str, &str, &str)]) -> camino::Utf8PathBuf {
    let dir = fresh("serving-pushdown");
    copy_tree(&repo().join("tests/trees/serving-pushdown"), &dir);
    for (file, from, to) in changes {
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
    }
    let root = utf8_path(dir);
    // Re-pin: read the digest the checker says the package has now.
    let c = checked(&root);
    for d in c.diags.items().iter().filter(|d| d.rule == "serving/a-pinned-package-that-changed") {
        let now = d.message.split("now has digest '").nth(1).and_then(|r| r.split('\'').next()).unwrap().to_string();
        let file = camino::Utf8PathBuf::from(d.span.file.as_str());
        let path = if file.is_absolute() { file } else { root.join(file) };
        let text = std::fs::read_to_string(&path).unwrap();
        let was = d.message.split("at digest '").nth(1).and_then(|r| r.split('\'').next()).unwrap();
        std::fs::write(&path, text.replace(was, &now)).unwrap();
    }
    root
}
