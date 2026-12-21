//! **An operator pool on AIBrix** (plan §8.3, §9 "operator pool"): a pool
//! whose work kind the record spells no role for gets no role label, and the
//! gateway is offered none of its pods. A step into it is refused in
//! `native` — naming the step and the kinds — and carried by the walker, a
//! hop in front of the gateway, in `staged`, where the roles still render.
//! A site that runs no walker cannot render it at all, and is told so.
//!
//! The deployment is written here, over a copy of `examples/serving`: prompts
//! read on one pool, answers written on another, and a third pool combining
//! the answers (a `combine` kind added to the second token engine's record).
//!
//! Mutations, measured (each made in `targets/aibrix.rs`, seen to fail the
//! test named, and undone):
//! - a role labelled with its pool's name when its kind is not spelled →
//!   `a_pool_of_an_unspelled_kind_gets_no_role_label_and_is_not_offered`;
//! - every step treated as the gateway's own → `native_refuses_the_step_and_staged_walks_it`
//!   (native chosen, nothing walked);
//! - a step the gateway cannot pair left out instead of refused in native →
//!   `native_refuses_the_step_and_staged_walks_it` (no refusal named);
//! - the walked step written as read → `a_site_with_no_walker_is_refused_by_name`.

mod support;

use std::path::Path;

use pact_render::record::CANNOT_CARRY;
use pact_render::targets::aibrix::Aibrix;
use pact_render::{Body, Mode, Piece, RenderSet, TargetRecord};
use serde_json::Value;
use support::*;

const DEPLOYMENT: &str = r#"description: chat-model-b reading prompts on one pool and writing answers on a second, then a third pool combining them.
cluster: site-a
work:
  read-prompt: {kind: prefill, counted-in: tokens, hands-on-every: request}
  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}
  combine: {kind: combine, counted-in: tokens, hands-on-every: request}
pools:
  readers:
    engine: token-engine-b
    can-run: [read-prompt]
    runs: [read-prompt]
    models: [chat-model-b]
    unit: {devices-per-pod: 2, parallel: {tp: 2}}
    runs-on: {devices: [{class: gpu-80g}]}
  writers:
    engine: token-engine-b
    can-run: [write-answer]
    runs: [write-answer]
    models: [chat-model-b]
    unit: {devices-per-pod: 2, parallel: {tp: 2}}
    runs-on: {devices: [{class: gpu-80g}]}
  combiners:
    engine: token-engine-b
    can-run: [combine]
    runs: [combine]
    models: [chat-model-b]
    unit: {devices-per-pod: 1, parallel: {tp: 1}}
    runs-on: {devices: [{class: gpu-80g}]}
hand-offs:
  kv: {from: readers, to: writers, carries: kv, every: request, over: [rdma, tcp], how: pull, on-failure: fail}
  answers: {from: writers, to: combiners, carries: kv, every: request, over: [rdma, tcp], how: pull, on-failure: fail}
route:
  starts-at: read-prompt
  then:
    - {from: read-prompt, to: write-answer, carries: kv, returns: none, bills: prompt}
    - {from: write-answer, to: combine, carries: kv}
  answers-from: combine
  when-the-picker-is-down: refuse
  admits: {memory-under: 0.9}
replicas:
  pools:
    readers: {at-least: 1, at-most: 8, follows: queue-depth}
    writers: {at-least: 1, at-most: 16, follows: running-requests}
    combiners: {at-least: 1, at-most: 4, follows: queue-depth}
"#;

const COMBINE: &str = "  combine:
    source: the engine's manual, combining answers (illustrative)
    counted-in: tokens
    sized-by: [text-tokens]
    streams: tokens
  draft:
";

fn catalogue() -> pact_loader::serving::Checked {
    let dir = fresh("aibrix-operator");
    copy_tree(&repo().join("examples/serving"), &dir);
    let engine = dir.join("engines/token-engine-b.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    let text = text.replacen("  draft:\n", COMBINE, 1);
    // A combining member is told so, as the engine's other kinds are.
    let text = text.replacen("    decode: [--role, decode]\n", "    decode: [--role, decode]\n    combine: [--role, combine]\n", 1);
    std::fs::write(&engine, text).unwrap();
    std::fs::create_dir_all(dir.join("deployments/chat-combine")).unwrap();
    std::fs::write(dir.join("deployments/chat-combine/deployment.yaml"), DEPLOYMENT).unwrap();
    let c = checked(&as_utf8(Path::new(&dir)));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn go(c: &pact_loader::serving::Checked, mode: Option<Mode>, profile: &[Piece]) -> RenderSet {
    let (rd, lock) = compile(c, "chat-combine");
    let record = TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "aibrix").unwrap();
    render(&rd, &lock, &[request("aibrix", &Aibrix, record, mode)], profile)
}

fn role_of<'v>(set: &'v RenderSet, pool: &str) -> &'v Value {
    let Body::Manifest(v) = &set.targets[0].objects[0].body else { panic!("a manifest") };
    v.pointer("/spec/template/spec/roles")
        .and_then(Value::as_array)
        .and_then(|rs| rs.iter().find(|r| r["template"]["metadata"]["labels"]["pact/pool"] == pool))
        .unwrap_or_else(|| panic!("a role for pool {pool}"))
}

#[test]
fn a_pool_of_an_unspelled_kind_gets_no_role_label_and_is_not_offered() {
    let c = catalogue();
    let record = TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "aibrix").unwrap();
    let role_key = record.spelling("pod-labels", "role", "key").unwrap();
    let model_key = record.spelling("pod-labels", "model", "key").unwrap();
    let set = go(&c, None, &every_piece());
    let combiners = &role_of(&set, "combiners")["template"]["metadata"]["labels"];
    assert!(combiners.get(role_key).is_none(), "{combiners:#}");
    assert!(combiners.get(model_key).is_none(), "the gateway is never offered a pool only the walker sends to: {combiners:#}");
    let readers = &role_of(&set, "readers")["template"]["metadata"]["labels"];
    assert!(readers.get(role_key).is_some() && readers.get(model_key).is_some(), "{readers:#}");
}

#[test]
fn native_refuses_the_step_and_staged_walks_it() {
    let c = catalogue();
    let set = go(&c, None, &every_piece());
    let t = &set.targets[0];
    assert_eq!(t.mode, Mode::Staged);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let (native, refused) = &t.why_not[0];
    assert_eq!(*native, Mode::Native);
    let step = refused
        .iter()
        .find(|r| r.rule == CANNOT_CARRY && r.path.as_deref() == Some("route.then.write-answer->combine"))
        .unwrap_or_else(|| panic!("{refused:#?}"));
    assert!(step.fact.contains("(decode)") && step.fact.contains("(combine)"), "{}", step.fact);
    // The pair the gateway routes stays its own; what it cannot pair, and the
    // request's way in and out, are the walker's.
    assert!(t.reads.iter().any(|r| r == "route.then.read-prompt->write-answer.carries"), "{:#?}", t.reads);
    for walked in ["route.then.write-answer->combine", "hand-offs.answers", "route.starts-at", "route.answers-from"] {
        assert!(t.carried.iter().any(|x| x.path == walked && x.by == Piece::Walker), "{walked}: {:#?}", t.carried);
    }
    assert!(t.loses.iter().any(|l| l.contains("walker")), "{:#?}", t.loses);
    // Asked for native alone, it is refused, naming the step.
    let only = go(&c, Some(Mode::Native), &every_piece());
    assert!(only.targets[0].refusals.iter().any(|r| r.path.as_deref() == Some("route.then.write-answer->combine")));
}

#[test]
fn a_site_with_no_walker_is_refused_by_name() {
    let c = catalogue();
    let no_walker: Vec<Piece> = every_piece().into_iter().filter(|p| *p != Piece::Walker).collect();
    let set = go(&c, None, &no_walker);
    let t = &set.targets[0];
    assert!(
        t.refusals
            .iter()
            .any(|r| r.rule == "serving/a-thin-piece-this-site-does-not-run" && r.path.as_deref() == Some("route.then.write-answer->combine")),
        "{:#?}",
        t.refusals
    );
}
