//! **A launch is filled from references, never left to guess** (docs/102
//! §4.5, plan §5.1 launch assembly).
//!
//! The hole: an engine's arguments name a launch variable — which machine of
//! a member this is, where the first one listens — and a target that does not
//! supply it would start every member with the same literal text. The
//! assembler fills static variables from the unit's layout, dynamic ones as
//! the target supplies them, and refuses, naming the variable, where the
//! target supplies none.
//!
//! Mutations, measured (in `crates/pact-render/src/launch.rs`):
//! - the `None =>` arm of `variable` returning the text with no refusal:
//!   `a_variable_the_target_does_not_supply_is_refused_by_name` fails;
//! - `world-size` computed as `nodes` alone:
//!   `static_variables_come_from_the_units_layout` fails;
//! - workers' arguments filled for a unit of one machine:
//!   `a_unit_of_one_machine_needs_no_worker_variables` fails.

mod support;

use pact_render::launch::{NOT_SUPPLIED, assemble, kernel, roots, statics};
use support::probe::RECORD;
use support::*;

#[test]
fn the_kernel_and_the_roots_are_read_from_the_fit_table() {
    let names: Vec<String> = kernel().into_iter().map(|v| v.name).collect();
    for v in ["rank", "node-rank", "nodes", "devices-per-node", "local-rank", "world-size", "leader-address", "leader-port", "dp-start-rank", "dp-local", "dp-size", "own-address"] {
        assert!(names.contains(&v.to_string()), "{v}");
    }
    assert_eq!(roots(), ["var:", "model.", "settings.", "port:", "storage:", "parallel.", "secret:", "tier.", "adapter.", "speaks.", "stop."]);
}

#[test]
fn static_variables_come_from_the_units_layout() {
    let (rd, _) = compile(&example(), "chat-pp2");
    let pool = &rd.pools[0];
    let s = statics(pool);
    assert_eq!(s["nodes"], pool.unit.pods.to_string());
    assert_eq!(s["devices-per-node"], pool.unit.devices_per_pod.to_string());
    assert_eq!(s["world-size"], (pool.unit.pods * pool.unit.devices_per_pod).to_string());
    assert!(pool.unit.pods > 1, "chat-pp2 spans machines");
}

#[test]
fn a_variable_the_target_supplies_is_written_as_it_reads_it() {
    let (rd, _) = compile(&example(), "chat-pp2");
    let pool = &rd.pools[0];
    let a = assemble(&rd, pool, &record("probe", RECORD), Some(&kubernetes()));
    assert!(a.refusals.is_empty(), "{:#?}", a.refusals);
    assert!(a.workers.contains(&"$(NODE_RANK)".to_string()), "{:?}", a.workers);
    assert!(a.workers.contains(&"$(LEADER)".to_string()));
    assert!(a.workers.contains(&pool.unit.pods.to_string()), "nodes, as a literal");
    assert_eq!(a.leader[1], pool.models[0], "model.name");
    assert_eq!(a.env["ENGINE_METRICS_PORT"], "9400", "port:metrics");
    assert!(a.leader.contains(&"--max-running-requests".to_string()) || pool.engine.settings.is_empty() || !a.unspelled.is_empty());
}

#[test]
fn a_variable_the_target_does_not_supply_is_refused_by_name() {
    let (rd, _) = compile(&example(), "chat-pp2");
    let bare = RECORD.split("supplies:").next().unwrap().to_string();
    let a = assemble(&rd, &rd.pools[0], &record("probe", &bare), Some(&kubernetes()));
    let r = a.refusals.iter().find(|r| r.fact.contains("'node-rank'")).expect("node-rank is refused");
    assert_eq!(r.rule, NOT_SUPPLIED);
    assert!(r.action.contains("supplies:"));
}

#[test]
fn a_unit_of_one_machine_needs_no_worker_variables() {
    let (rd, _) = compile(&example(), "chat-b-pd");
    let bare = RECORD.split("supplies:").next().unwrap().to_string();
    let a = assemble(&rd, &rd.pools[0], &record("probe", &bare), Some(&kubernetes()));
    assert!(a.refusals.is_empty(), "{:#?}", a.refusals);
    assert_eq!(a.leader, ["serve", "chat-model-b", "--port", "8000", "--devices", "2", "--tp", "2", "--dp", "1", "--ep", "1", "--role", "prefill", "--host-cache-gib", "256", "--disk-cache-gb", "2000", "--shared-cache", "cluster-kv"]);
}

/// An axis is filled from the unit's layout, 1 where the unit does not split
/// on it; the field is written only where the launch named it.
#[test]
fn an_axis_is_filled_from_the_layout_and_counted_written_only_when_named() {
    let (rd, _) = compile(&example(), "chat-pp2");
    let pool = &rd.pools[0];
    let a = assemble(&rd, pool, &record("probe", RECORD), Some(&kubernetes()));
    let after = |flag: &str| a.leader[a.leader.iter().position(|x| x == flag).unwrap() + 1].clone();
    assert_eq!((after("--tp"), after("--pp")), ("4".to_string(), "2".to_string()));
    assert!(a.wrote.contains("unit.parallel.tp") && a.wrote.contains("unit.parallel.pp"), "{:?}", a.wrote);
    assert!(a.unwritten.is_empty(), "{:?}", a.unwritten);
    let mut bare = pool.clone();
    if let Some(l) = bare.engine.launch.as_mut() {
        l.leader.retain(|x| x != "--pp" && x != "parallel.pp");
        l.workers.retain(|x| x != "--pp" && x != "parallel.pp");
    }
    let a = assemble(&rd, &bare, &record("probe", RECORD), Some(&kubernetes()));
    assert!(a.unwritten("unit.parallel.pp").is_some_and(|why| why.contains("'pp'")), "{:?}", a.unwritten);
    assert!(!a.wrote.contains("unit.parallel.pp"));
}
