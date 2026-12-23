//! **Kubernetes with no serving operator on it: a Deployment per pool and a
//! Service per pool that answers** (docs/102 §9.3).
//!
//! Goldens: `tests/golden/kubernetes/{chat-a,picture}.yaml` (bless with
//! `PACT_BLESS=1`; the revision label written `REVISION`).

mod support;

use std::path::Path;

use pact_render::record::CANNOT_CARRY;
use pact_render::{Body, Lock, RenderSet, Rendered, ResolvedDeployment, TargetRecord, yaml};
use serde_json::{Value, json};
use support::*;

fn example_record(name: &str) -> TargetRecord {
    TargetRecord::from_catalogue(&example().catalogue(), "render-targets", name).expect("a record of the example")
}

fn on_kubernetes(d: &str) -> (RenderSet, ResolvedDeployment, Lock) {
    let (rd, lock) = compile(&example(), d);
    let r = pact_render::renderer("kubernetes").expect("kubernetes is built in");
    let set = render(&rd, &lock, &[request("kubernetes", r, example_record("kubernetes"), None)], &every_piece());
    (set, rd, lock)
}

fn manifests(t: &Rendered) -> Vec<Value> {
    t.objects
        .iter()
        .filter_map(|o| match &o.body {
            Body::Manifest(v) => Some(v.clone()),
            Body::Text { .. } => None,
        })
        .collect()
}

fn golden(name: &str) -> Vec<Value> {
    let (set, _, lock) = on_kubernetes(name);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let text = yaml::emit_all(&manifests(t)).replace(&lock.short(), "REVISION");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/kubernetes").join(format!("{name}.yaml"));
    if std::env::var_os("PACT_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} (bless with PACT_BLESS=1)", path.display()));
    assert_eq!(text, want, "{} differs; bless with PACT_BLESS=1 after reviewing", path.display());
    manifests(t)
}

#[test]
fn a_pool_is_a_deployment_and_a_service_over_its_pods() {
    let all = golden("chat-a");
    let [workload, service] = all.as_slice() else { panic!("{all:#?}") };
    assert_eq!((&workload["kind"], &service["kind"]), (&json!("Deployment"), &json!("Service")));
    let labels = workload["spec"]["template"]["metadata"]["labels"].as_object().unwrap();
    for chosen in [&workload["spec"]["selector"]["matchLabels"], &service["spec"]["selector"]] {
        let chosen = chosen.as_object().unwrap();
        assert!(chosen.iter().all(|(k, v)| labels.get(k) == Some(v)), "{chosen:?} picks its own pods");
        // A selector may not change once written, so it never names what a
        // new revision changes.
        assert!(!chosen.contains_key("pact/revision") && !chosen.contains_key("pact/unit"), "{chosen:?}");
    }
    golden("picture");
}

#[test]
fn a_unit_of_several_pods_is_refused_by_name() {
    let (set, _, _) = on_kubernetes("chat-pp2");
    let t = &set.targets[0];
    let why: Vec<_> = t.refusals.iter().filter(|r| r.rule == CANNOT_CARRY).collect();
    assert!(why.iter().any(|r| r.fact.contains("2 pods started together") && r.action.contains("starts a group of pods as one")), "{:#?}", t.refusals);
}

#[test]
fn a_deployment_is_read_back_as_its_pools_units() {
    let (set, rd, lock) = on_kubernetes("chat-a");
    let r = pact_render::renderer("kubernetes").unwrap();
    let mut objects = set.targets[0].objects.clone();
    if let Body::Manifest(v) = &mut objects[0].body {
        v["status"] = json!({"readyReplicas": 1});
    }
    let seen = r.observe(&objects, &example_record("kubernetes"));
    assert_eq!(seen.units.len(), 1);
    let u = &seen.units[0];
    assert_eq!((u.unit.as_str(), u.revision.as_deref()), (labels_unit(&rd).as_str(), Some(lock.short().as_str())));
    assert_eq!((u.replicas, u.ready, u.pool.as_deref()), (Some(1), Some(1), Some("together")));
}

/// The unit label the pods of the one pool of `rd` carry.
fn labels_unit(rd: &ResolvedDeployment) -> String {
    let lock = compile(&example(), &rd.deployment).1;
    pact_render::names::pod_labels(rd, &lock, &rd.pools[0].name, &[]).into_iter().find(|(k, _)| k == "pact/unit").unwrap().1
}
