//! **dynamo `observe` reads PACT's generation and the drained mark**
//! (docs/102 §8.7 rules 3 and 9; plan §4.6, the phase-2 deferrals on
//! `observe()`).
//!
//! A revision the planner rendered under fence generation 7
//! (`revision.generation`) is read back with each unit's pool
//! (`pact/pool`) and that generation (`pact/generation`, on every pod
//! template the renderer wrote); a unit the engine agent drained carries
//! `pact/drained: yes`, which no renderer writes, and is read back drained.
//! Ready replicas are read from the graph's per-component status
//! (`status.components.<component>.readyReplicas`); restarts are left
//! unknown.
//!
//! The hole: an observer that cannot say under which generation a unit was
//! written, or that a unit is drained, lets a stale writer's units pass for
//! the fence's and leaves a drained unit drained when its lease runs out.
//!
//! Mutations, measured (in `crates/pact-render/src/targets/dynamo/observe.rs`):
//! `generation` left unread fails `each_unit_says_the_generation_it_was_rendered_under`;
//! `drained` read from the replica count alone fails
//! `a_unit_the_engine_agent_drained_reads_drained`; `ready` read from the
//! graph's top-level status fails `ready_replicas_are_the_components_own`.

mod support;

use pact_render::{Body, Object, Renderer, TargetRecord};
use serde_json::{Value, json};
use support::*;

/// Every label map of `objects` that names a pool (`pact/pool: <pool>`), or
/// every map holding `key`, given `extra` (as the engine agent or the target
/// would write it).
fn label(objects: &mut [Object], key: &str, pool: Option<&str>, extra: (&str, Value)) {
    fn walk(v: &mut Value, key: &str, pool: Option<&str>, extra: &(&str, Value)) {
        match v {
            Value::Object(m) => {
                let hit = match pool {
                    Some(p) => m.get(key).and_then(Value::as_str) == Some(p),
                    None => m.contains_key(key),
                };
                if hit {
                    m.insert(extra.0.to_string(), extra.1.clone());
                }
                m.values_mut().for_each(|x| walk(x, key, pool, extra));
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, key, pool, extra)),
            _ => {}
        }
    }
    for o in objects {
        if let Body::Manifest(v) = &mut o.body {
            walk(v, key, pool, &extra);
        }
    }
}

fn record_of(c: &pact_loader::serving::Checked, name: &str) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", name).unwrap_or_else(|| panic!("no record {name}"))
}

fn rendered(generation: Option<u64>) -> (Vec<Object>, TargetRecord, &'static dyn Renderer, String) {
    let c = example();
    let record = record_of(&c, "dynamo");
    let r = pact_render::renderer(record.renderer.as_deref().unwrap_or_default()).unwrap();
    let (mut rd, lock) = compile(&c, "chat-b-pd");
    rd.revision.generation = generation;
    let set = render(&rd, &lock, &[request("dynamo", r, record.clone(), None)], &every_piece());
    assert!(!set.refused(), "{:#?}", set.targets[0].refusals);
    (set.targets[0].objects.clone(), record, r, lock.short())
}

#[test]
fn each_unit_says_the_generation_it_was_rendered_under() {
    let (objects, record, r, short) = rendered(Some(7));
    let seen = r.observe(&objects, &record);
    assert!(!seen.units.is_empty());
    for u in &seen.units {
        assert_eq!(u.generation, Some(7), "{u:?}");
        assert_eq!(u.revision.as_deref(), Some(short.as_str()));
        assert!(matches!(u.pool.as_deref(), Some("readers" | "writers")), "{u:?}");
        assert!(!u.drained, "a renderer never writes `pact/drained`");
    }
    let pools: Vec<&str> = seen.units.iter().filter_map(|u| u.pool.as_deref()).collect();
    assert!(pools.contains(&"readers") && pools.contains(&"writers"), "{pools:?}");
    let (objects, record, r, _) = rendered(None);
    assert!(r.observe(&objects, &record).units.iter().all(|u| u.generation.is_none()), "no generation when none was set");
}

#[test]
fn a_unit_the_engine_agent_drained_reads_drained() {
    let (mut objects, record, r, _) = rendered(Some(7));
    label(&mut objects, "pact/pool", Some("readers"), ("pact/drained", json!("yes")));
    let seen = r.observe(&objects, &record);
    for u in &seen.units {
        assert_eq!(u.drained, u.pool.as_deref() == Some("readers"), "{u:?}");
    }
}

#[test]
fn ready_replicas_are_the_components_own() {
    let (mut objects, record, r, _) = rendered(Some(7));
    assert!(r.observe(&objects, &record).units.iter().all(|u| u.ready.is_none()), "unknown until the target reports it");
    for o in &mut objects {
        if let Body::Manifest(v) = &mut o.body {
            let names: Vec<String> = v["spec"]["components"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str().map(str::to_string)).collect();
            let status: serde_json::Map<String, Value> = names.iter().map(|n| (n.clone(), json!({"readyReplicas": 1}))).collect();
            v["status"] = json!({"components": status, "readyReplicas": 9});
        }
    }
    let seen = r.observe(&objects, &record);
    assert!(seen.units.iter().all(|u| u.ready == Some(1)), "{:#?}", seen.units);
    assert!(seen.units.iter().all(|u| u.restarts.is_none()));
}
