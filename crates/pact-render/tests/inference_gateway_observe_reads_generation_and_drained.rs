//! **The inference gateway's `observe` names each pool and the generation
//! it was written under** (docs/102 §8.7 rules 3 and 9; plan §4.6, the
//! phase-2 deferrals on `observe()`).
//!
//! Each unit an InferencePool fronts is read back with its pool, and with
//! the fence generation the pool object was written under when its labels
//! carry `pact/generation`. A gateway's own drain is not a unit's: nothing
//! here is drained. The gateway replicas' configuration generations are
//! left empty — the InferencePool's status holds per parent Gateway only a
//! `parentRef` and `conditions`, no generation a replica acknowledged — and
//! PACT's own gateway reports its acknowledgements through the
//! observed-state file.
//!
//! Mutations, measured (in `crates/pact-render/src/targets/inference_gateway.rs`
//! `observe`): `pool` left unread fails `each_unit_names_its_pool`; the
//! generation left unread fails
//! `the_generation_on_the_pool_object_is_read_back`; a replica generation
//! made up from the object's own fails
//! `no_replica_acknowledgement_is_made_up`.

mod support;

use pact_render::{Body, Object, TargetRecord};
use serde_json::Value;
use support::*;

fn example_record(name: &str) -> TargetRecord {
    let text = std::fs::read_to_string(repo().join(format!("examples/serving/records/render-targets/{name}.yaml"))).unwrap();
    record(name, &text)
}

fn gateway_objects() -> (Vec<Object>, TargetRecord) {
    let (mut rd, lock) = compile(&example(), "chat-b-pd");
    rd.revision.generation = Some(7);
    let (lws, gw) = (example_record("lws"), example_record("llm-d"));
    let renderer = |r: &TargetRecord| pact_render::renderer(r.renderer.as_deref().unwrap_or_default()).unwrap();
    let set = [request("lws", renderer(&lws), lws.clone(), None), request("llm-d", renderer(&gw), gw.clone(), None)];
    let set = render(&rd, &lock, &set, &every_piece());
    let t = set.targets.iter().find(|t| t.target == "llm-d").unwrap();
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    (t.objects.clone(), gw)
}

fn observe(objects: &[Object], record: &TargetRecord) -> pact_render::ObservedSlice {
    pact_render::renderer(record.renderer.as_deref().unwrap_or_default()).unwrap().observe(objects, record)
}

#[test]
fn each_unit_names_its_pool() {
    let (objects, record) = gateway_objects();
    let seen = observe(&objects, &record);
    let pools: Vec<(String, Option<String>)> = seen.units.iter().map(|u| (u.unit.clone(), u.pool.clone())).collect();
    assert_eq!(
        pools,
        [
            ("chat-b-pd#pool/readers/unit".to_string(), Some("readers".to_string())),
            ("chat-b-pd#pool/writers/unit".to_string(), Some("writers".to_string()))
        ]
    );
    assert!(seen.units.iter().all(|u| !u.drained));
}

/// The render writes `pact/generation` on every object it labels, the pool
/// object among them, and `observe` reads it back.
///
/// Mutation, measured: `object_labels` not writing the generation fails the
/// first assertion (and so the read-back).
#[test]
fn the_generation_on_the_pool_object_is_read_back() {
    let (objects, record) = gateway_objects();
    let labelled: Vec<&str> = objects
        .iter()
        .filter_map(|o| match &o.body {
            Body::Manifest(m) if m.pointer("/metadata/labels/pact~1revision").is_some() => m.pointer("/metadata/labels/pact~1generation").and_then(Value::as_str),
            _ => None,
        })
        .collect();
    assert!(!labelled.is_empty() && labelled.iter().all(|g| *g == "7"), "every labelled object carries its generation: {labelled:?}");
    let seen = observe(&objects, &record);
    assert!(!seen.units.is_empty() && seen.units.iter().all(|u| u.generation == Some(7)), "{:#?}", seen.units);
}

#[test]
fn no_replica_acknowledgement_is_made_up() {
    let (objects, record) = gateway_objects();
    assert!(observe(&objects, &record).gateway_replicas.is_empty());
}
