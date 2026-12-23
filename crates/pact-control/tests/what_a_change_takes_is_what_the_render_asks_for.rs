//! What the control half works out agrees with what the render wrote: the
//! devices an instance takes, the lines the walker is said to carry, and the
//! revision a figure was measured at.

mod support;

use pact_control::change::simulate::shape_of_target;
use pact_control::figures::publish::publish;
use pact_render::Piece;
use serde_json::Value;
use support::*;

/// The `(class, devices)` instances 1 to `n` of `pool` take.
fn takes(tree: &str, changes: &[(&str, &str, &str)], deployment: &str, pool: &str, n: u32) -> Vec<(String, i64)> {
    let c = checked(&overlay(tree, changes));
    let (rd, _) = compile(&c, deployment);
    let shape = shape_of_target(&rd).0.into_iter().map(|(_, s)| s).find(|s| s.pool == pool).expect("the pool's unit");
    (1..=n).map(|i| shape.takes(i)).collect()
}

/// A pool on two classes deals its members over both; a unit of unlike
/// members takes them all; a quarter of a device four times over is counted
/// as asked, not as four devices.
///
/// Mutations, measured: `takes` answering the first group always fails the
/// first; counting `devices-per-pod` for the unit fails the second; leaving
/// the share out of a many-device member fails the third.
#[test]
fn an_instance_takes_the_devices_its_group_asks_for() {
    let mixed = takes("serving-render-edges", &[], "mixed-pool", "together", 5);
    let of = |class: &str| mixed.iter().filter(|(c, _)| c == class).count();
    assert_eq!((of("gpu-80g"), of("gpu-48g")), (3, 2), "{mixed:?}");
    assert_eq!(takes("serving-render-edges", &[], "members-unit", "split", 1), [("gpu-80g".to_string(), 6)]);
    let four = [(
        "deployments/rerank-items/deployment.yaml",
        "    unit: {devices-per-pod: 1, parallel: {tp: 1}}",
        "    unit: {devices-per-pod: 4, parallel: {tp: 4}}",
    )];
    let shared = takes("", &four, "rerank-items", "rankers", 1);
    assert_eq!(shared[0].1, 1, "four processes at a quarter each: {shared:?}");
}

/// A measurement of another revision is no figure of this one.
///
/// Mutation, measured: `taken_at` answering `true` publishes it.
#[test]
fn a_figure_measured_at_another_revision_is_not_published() {
    let file = "measurements/chat-a.yaml";
    let text = std::fs::read_to_string(repo().join("examples/serving").join(file)).unwrap();
    let line = text.lines().find(|l| l.starts_with("revision:")).expect("the measurement names its revision").to_string();
    let row = |changes: &[(&str, &str, &str)]| {
        let c = checked(&overlay("", changes));
        let (rd, _) = compile(&c, "chat-a");
        publish(&c.catalogue(), &rd).into_iter().next().unwrap()
    };
    let here = row(&[]);
    assert!(here.speed.to_string().contains("provenance"), "{here:?}");
    let other = format!("revision: \"sha256:{}\"", "0".repeat(64));
    for to in [other.as_str(), ""] {
        let elsewhere = row(&[(file, &line, to)]);
        assert!(!elsewhere.speed.to_string().contains("provenance"), "{:?}", elsewhere.speed);
    }
}

/// The value `plan` holds for the carried line `path`.
fn planned(plan: &Value, path: &str) -> Option<Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let named = |list: &str, key: &str, name: &str| plan[list].as_array()?.iter().find(|x| x[key] == name).cloned();
    match parts.as_slice() {
        ["hand-offs", name, key @ ..] => plan["hand-offs"][name].get(key.join(".")).cloned(),
        ["route", "chooses-by", scorer] => named("choosers", "scorer", scorer),
        ["route", "chooses-by", scorer, key] => named("choosers", "scorer", scorer)?.get(key).cloned(),
        ["route", "rounds", work, "at-most"] => plan["rounds"].get(work).cloned(),
        ["route", "then"] => plan.get("hops").cloned(),
        ["route", "then", step, rest @ ..] => {
            let (from, to) = step.split_once("->")?;
            let hop = plan["hops"].as_array()?.iter().find(|h| h["from-work"] == from && h["to-work"] == to)?;
            rest.first().map_or(Some(hop.clone()), |k| hop.get(k).cloned())
        }
        ["route", key] => plan.get(key).cloned(),
        ["route", key, rest @ ..] => plan[key].get(rest.join(".")).cloned(),
        _ => None,
    }
    .filter(|v| !v.is_null())
}

/// Every line a render says the walker carries is in the walker's plan.
///
/// Mutations, measured: the plan's JSON leaving out `splits` fails this; so
/// does leaving out `hand-offs`, and `when-the-picker-is-down` read only
/// where it was written.
#[test]
fn what_the_walker_is_said_to_carry_is_in_its_plan() {
    let c = example();
    let mut seen = 0;
    let mut missing = Vec::new();
    for name in ["chat-a", "chat-b-pd", "chat-pp2", "moe-pd", "listen", "speak", "picture", "decide"] {
        let (rd, lock) = compile(&c, name);
        let plan = pact_control::walker::plan(&rd).to_json();
        for target in ["lws", "kserve", "slurm", "bare-metal"] {
            for t in &render(&rd, &lock, &c, &[target]).targets {
                for carried in t.carried.iter().filter(|x| x.by == Piece::Walker) {
                    seen += 1;
                    if planned(&plan, &carried.path).is_none() {
                        missing.push(format!("{name}: {}", carried.path));
                    }
                }
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "{missing:#?}");
    assert!(seen > 100, "only {seen} lines carried");
}
