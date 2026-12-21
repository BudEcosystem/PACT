//! **The inference gateway beside the LeaderWorkerSet target**
//! (`--target lws --target llm-d`, plan §5.6, §8.5): `chat-b-pd` rendered with
//! the real workload target. The gateway is rendered first; the role labels
//! its picker keeps prefill and decode members by reach the pod templates LWS
//! writes, in the same label map as the pool's own standard labels, so the
//! InferencePool's selector and the picker's profiles find the pods LWS
//! starts. Neither target refuses.
//!
//! A member that spans machines and answers on its leader alone (`chat-pp2`):
//! the gateway asks for a label on the pods that answer (`pact/serves`),
//! LWS puts it on the leader's template only, and the InferencePool selects
//! by it, so the picker never counts a worker that answers no calls.
//! Mutation, measured: LWS giving its workers the leader's labels fails
//! `the_picker_selects_only_the_pods_that_answer`.
//!
//! Mutation, measured: the `want_pod_label` call removed from
//! `targets/inference_gateway.rs`: no LWS pod template carries
//! `llm-d.ai/role`, and `the_role_labels_reach_the_pods_lws_starts` fails.
//!
//! And each field has one account: LWS says a thin piece carries a field only
//! when the field was given to it or to no target of the set
//! (`Slice::unassigned`), so the route the gateway reads is not also said to
//! be carried by the walker for LWS. Mutation, measured: the filter on
//! `carrier(..)` in `targets/lws.rs` `fn the_rest` taken out:
//! `lws_leaves_to_the_gateway_what_the_gateway_reads` fails.

mod support;

use pact_render::{Body, RenderSet, TargetRecord};
use serde_json::Value;
use support::*;

fn example_record(name: &str) -> TargetRecord {
    let text = std::fs::read_to_string(repo().join(format!("examples/serving/records/render-targets/{name}.yaml"))).unwrap();
    record(name, &text)
}

fn rendered() -> RenderSet {
    rendered_of("chat-b-pd")
}

fn rendered_of(deployment: &str) -> RenderSet {
    let (rd, lock) = compile(&example(), deployment);
    let (lws, gw) = (example_record("lws"), example_record("llm-d"));
    let renderer = |r: &TargetRecord| pact_render::renderer(r.renderer.as_deref().unwrap_or_default()).unwrap_or_else(|| panic!("{} is built in", r.name));
    let set = [request("lws", renderer(&lws), lws.clone(), None), request("llm-d", renderer(&gw), gw.clone(), None)];
    render(&rd, &lock, &set, &every_piece())
}

/// Every map in `v` (at any depth) that holds `key: value`.
fn maps_with<'a>(v: &'a Value, key: &str, value: &str, out: &mut Vec<&'a serde_json::Map<String, Value>>) {
    match v {
        Value::Object(m) => {
            if m.get(key).and_then(Value::as_str) == Some(value) {
                out.push(m);
            }
            m.values().for_each(|x| maps_with(x, key, value, out));
        }
        Value::Array(a) => a.iter().for_each(|x| maps_with(x, key, value, out)),
        _ => {}
    }
}

#[test]
fn the_role_labels_reach_the_pods_lws_starts() {
    let set = rendered();
    for t in &set.targets {
        assert!(t.refusals.is_empty(), "{}: {:#?}", t.target, t.refusals);
    }
    let lws = set.targets.iter().find(|t| t.target == "lws").unwrap();
    for (pool, role) in [("readers", "prefill"), ("writers", "decode")] {
        let mut labelled = Vec::new();
        for o in &lws.objects {
            if let Body::Manifest(v) = &o.body {
                maps_with(v, "pact/pool", pool, &mut labelled);
            }
        }
        assert!(!labelled.is_empty(), "LWS writes pods for {pool}");
        assert!(
            labelled.iter().all(|m| m.get("llm-d.ai/role").and_then(Value::as_str) == Some(role)),
            "every pod template of {pool} carries the role {role}: {labelled:#?}"
        );
    }
    // The gateway's pool selects what those pods carry.
    let gw = set.targets.iter().find(|t| t.target == "llm-d").unwrap();
    let pool = gw.objects.iter().find(|o| o.kind == "InferencePool").unwrap();
    let Body::Manifest(v) = &pool.body else { unreachable!() };
    let selector = v.pointer("/spec/selector/matchLabels").and_then(Value::as_object).unwrap();
    let mut pods = Vec::new();
    for o in &lws.objects {
        if let Body::Manifest(v) = &o.body {
            maps_with(v, "pact/deployment", "chat-b-pd", &mut pods);
        }
    }
    let selected: Vec<_> = pods.iter().filter(|m| selector.iter().all(|(k, val)| m.get(k) == Some(val))).collect();
    assert!(selected.len() >= 2, "the selector {selector:?} picks the pods of both pools");
}

#[test]
fn lws_leaves_to_the_gateway_what_the_gateway_reads() {
    let set = rendered();
    let lws = set.targets.iter().find(|t| t.target == "lws").unwrap();
    let gw = set.targets.iter().find(|t| t.target == "llm-d").unwrap();
    let read_by_gateway: Vec<&String> = gw.reads.iter().filter(|r| r.starts_with("route.")).collect();
    assert!(!read_by_gateway.is_empty(), "the gateway reads the route");
    let twice: Vec<&String> = lws.carried.iter().map(|c| &c.path).filter(|p| read_by_gateway.contains(p)).collect();
    assert!(twice.is_empty(), "LWS also says a piece carries what the gateway reads: {twice:?}");

    // Alone, LWS says the walker carries the route: no target was given it.
    let (rd, lock) = compile(&example(), "chat-b-pd");
    let record = example_record("lws");
    let renderer = pact_render::renderer(record.renderer.as_deref().unwrap_or_default()).unwrap();
    let alone = render(&rd, &lock, &[request("lws", renderer, record.clone(), None)], &every_piece());
    let carried: Vec<&String> = alone.targets[0].carried.iter().map(|c| &c.path).collect();
    assert!(read_by_gateway.iter().all(|p| carried.contains(p)), "alone, LWS has the route carried: {carried:?}");
}

#[test]
fn the_picker_selects_only_the_pods_that_answer() {
    let set = rendered_of("chat-pp2");
    for t in &set.targets {
        assert!(t.refusals.is_empty(), "{}: {:#?}", t.target, t.refusals);
    }
    let lws = set.targets.iter().find(|t| t.target == "lws").unwrap();
    let gw = set.targets.iter().find(|t| t.target == "llm-d").unwrap();
    let pool = gw.objects.iter().find(|o| o.kind == "InferencePool").unwrap();
    let Body::Manifest(p) = &pool.body else { unreachable!() };
    let selector = p.pointer("/spec/selector/matchLabels").and_then(Value::as_object).unwrap().clone();
    let group = lws.objects.iter().find(|o| o.kind == "LeaderWorkerSet").unwrap();
    let Body::Manifest(g) = &group.body else { unreachable!() };
    let labels = |template: &str| g.pointer(&format!("/spec/leaderWorkerTemplate/{template}/metadata/labels")).and_then(Value::as_object).cloned().unwrap();
    let selects = |m: &serde_json::Map<String, Value>| selector.iter().all(|(k, v)| m.get(k) == Some(v));
    assert!(selects(&labels("leaderTemplate")), "the leader answers, and is selected: {selector:?}");
    assert!(!selects(&labels("workerTemplate")), "a worker answers no calls, and is selected: {selector:?}");
}
