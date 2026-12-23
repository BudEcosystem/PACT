//! **A renderer writes only through its record's slots** (plan §5.3, §5.9),
//! the slot's path chosen by the target's version, and the pod template it
//! shares with every pod-running target is written the same way.
//!
//! The hole: a field path written in renderer code is target knowledge no
//! record cites and no version selects; the next release of the target moves
//! the field and the renderer writes the old one in silence.
//!
//! Mutations, measured:
//! - in `record.rs`, the `(Some(range), Some(v))` arm made `true` (every
//!   alternative admits every version): `a_slot_follows_the_targets_version`
//!   fails;
//! - in `write.rs`, `Writer::slot` dropping the refusal of a slot the record
//!   does not list (the `Err` arm made `None` with nothing said):
//!   `a_slot_the_record_does_not_list_is_refused_by_name` fails;
//! - in `kube.rs`, the device limit written as twice `devices_per_pod`:
//!   `the_pod_template_asks_for_the_devices_of_one_machine` fails.

mod support;

use pact_render::{Body, Lock, Mode, Phase, Slice, TargetKind, Writer, kube, launch, names};
use serde_json::json;
use support::probe::{Probe, RECORD};
use support::*;

const NATIVE: &[Mode] = &[Mode::Native];

fn probe(script: support::probe::Script) -> Probe {
    Probe {
        id: "probe",
        kind: TargetKind::Workload,
        modes: NATIVE,
        script,
    }
}

fn workloads(s: &Slice, _: &Lock, _: Mode, w: &mut Writer) {
    for pool in &s.resolved.pools {
        let name = names::object_name(s.record, &s.resolved.deployment, Some(&pool.name), None);
        let mut d = w.draft("workload", &name);
        if let Some(n) = pool.replicas.as_ref().and_then(|r| r.at_least) {
            w.set(&mut d, "replicas", &[], json!(n));
        }
        let assembled = launch::assemble(s.resolved, pool, s.record, s.substrate);
        let labels = names::pod_labels(s.resolved, &pool.name, &s.wanted_pod_labels);
        let pod = kube::pod_template(
            w,
            &kube::PodTemplate {
                rd: s.resolved,
                pool,
                launch: &assembled,
                role: kube::Role::Leader,
                class: None,
                labels: &labels,
            },
        );
        w.put(&mut d, "pod-template", &[], pod);
        let id = w.finish(d, "workload", &name, &format!("{name}.yaml"));
        w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        w.verify(&id, "ready", &[], "true");
    }
}

fn rendered(record_text: &str, script: support::probe::Script, deployment: &str) -> pact_render::Rendered {
    let (rd, lock) = compile(&example(), deployment);
    let p = probe(script);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", record_text), Some(Mode::Native))], &every_piece());
    set.targets.into_iter().next().unwrap()
}

fn manifest(t: &pact_render::Rendered) -> serde_json::Value {
    match &t.objects[0].body {
        Body::Manifest(v) => v.clone(),
        Body::Text { .. } => panic!("a manifest"),
    }
}

/// Every leaf of `v`, as a dotted path with list entries by index.
fn leaves(v: &serde_json::Value, at: String, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) if !m.is_empty() => m.iter().for_each(|(k, x)| leaves(x, if at.is_empty() { k.clone() } else { format!("{at}.{k}") }, out)),
        serde_json::Value::Array(a) if !a.is_empty() => a.iter().enumerate().for_each(|(i, x)| leaves(x, format!("{at}.{i}"), out)),
        _ => out.push(at),
    }
}

#[test]
fn a_slot_follows_the_targets_version() {
    let new = manifest(&rendered(RECORD, workloads, "chat-a"));
    assert_eq!(new["spec"]["replicas"], json!(1));
    let old = manifest(&rendered(&RECORD.replace(r#"build: {version: "2.0"}"#, r#"build: {version: "1.5"}"#), workloads, "chat-a"));
    assert_eq!(old["spec"]["count"], json!(1));
    assert!(old["spec"].get("replicas").is_none());
}

#[test]
fn a_slot_the_record_does_not_list_is_refused_by_name() {
    fn writes_a_stranger(s: &Slice, _: &Lock, _: Mode, w: &mut Writer) {
        let mut d = w.draft("workload", "x");
        w.set(&mut d, "not-a-slot", &[], json!(1));
        w.finish(d, "workload", "x", "x.yaml");
        let _ = s;
    }
    let t = rendered(RECORD, writes_a_stranger, "chat-a");
    let r = t.refusals.iter().find(|r| r.fact.contains("'not-a-slot'")).expect("the stranger is refused");
    assert_eq!(r.rule, "serving/a-target-that-cannot-carry-it");
    assert!(r.action.contains("slots:"));
    assert!(manifest(&t).get("not-a-slot").is_none());
}

#[test]
fn every_leaf_written_lies_under_a_slot_the_records_list() {
    let t = rendered(RECORD, workloads, "chat-b-pd");
    let sub = kubernetes();
    let rec = record("probe", RECORD);
    for used in &t.slots_used {
        let (who, slot) = used.split_once(':').unwrap();
        let listed = if who == "probe" { rec.slots.contains_key(slot) } else { who == "kubernetes" && sub.slots.contains_key(slot) };
        assert!(listed, "{used} is a slot of its record");
    }
    for o in &t.objects {
        let Body::Manifest(v) = &o.body else { continue };
        let written: Vec<String> = t.written.iter().find(|(id, _)| *id == o.id).map(|(_, w)| w.clone()).unwrap_or_default();
        let mut all = Vec::new();
        leaves(v, String::new(), &mut all);
        for leaf in all {
            assert!(
                written.iter().any(|w| leaf == *w || leaf.starts_with(&format!("{w}."))),
                "{leaf} of {} was written through no slot (written: {written:?})",
                o.id
            );
        }
    }
    // The check reads something: a raw write is caught.
    let mut raw = manifest(&t);
    raw["spec"]["raw"] = json!("x");
    let mut all = Vec::new();
    leaves(&raw, String::new(), &mut all);
    let written = &t.written[0].1;
    assert!(all.iter().any(|l| !written.iter().any(|w| l == w || l.starts_with(&format!("{w}.")))));
}

#[test]
fn the_pod_template_asks_for_the_devices_of_one_machine() {
    let t = rendered(RECORD, workloads, "chat-b-pd");
    assert!(t.refusals.is_empty() || t.refusals.iter().all(|r| r.rule == "serving/an-unrenderable-required-field"), "{:#?}", t.refusals);
    let v = manifest(&t);
    let pod = &v["spec"]["template"];
    let c = &pod["spec"]["containers"][0];
    assert_eq!(c["name"], json!(kube::CONTAINER));
    assert_eq!(c["image"], json!("registry.example/token-engine-b:2.1"));
    assert_eq!(c["resources"]["limits"]["example.com/accelerator"], json!("2"), "two devices on one machine");
    assert_eq!(
        c["args"],
        json!([
            "serve", "chat-model-b", "--port", "8000", "--devices", "2", "--tp", "2", "--dp", "1", "--ep", "1", "--role", "prefill", "--host-cache-gib", "256", "--disk-cache-gb", "2000",
            "--shared-cache", "cluster-kv"
        ])
    );
    assert_eq!(c["readinessProbe"]["httpGet"]["path"], json!("/ready"));
    assert_eq!(pod["metadata"]["labels"]["pact/pool"], json!("readers"));
    assert_eq!(pod["metadata"]["labels"]["pact/deployment"], json!("chat-b-pd"));
    assert!(pod["metadata"]["labels"].get("pact/revision").is_none(), "a revision restarts no pod");
    assert_eq!(v["metadata"]["labels"]["pact/revision"].as_str().unwrap().len(), 12);
    let mounts = c["volumeMounts"].as_array().unwrap();
    assert!(mounts.iter().any(|m| m["mountPath"] == json!("/mnt/models")));
    assert_eq!(v["apiVersion"], json!("example.test/v1"));
    assert_eq!(v["kind"], json!("Workload"));
    assert!(t.ops.iter().any(|o| o.phase == Phase::Verify && o.condition.as_ref().is_some_and(|c| c.path == "status.ready")));
}

#[test]
fn a_name_longer_than_the_target_takes_is_cut_and_kept_apart() {
    let rec = record("probe", RECORD);
    assert_eq!(rec.name_length(), 40);
    let long = names::object_name(&rec, "a-deployment-with-a-rather-long-name", Some("and-a-long-pool"), None);
    assert_eq!(long.len(), 40);
    let other = names::object_name(&rec, "a-deployment-with-a-rather-long-name", Some("and-a-long-pool-2"), None);
    assert_ne!(long, other);
    assert_eq!(names::object_name(&rec, "chat-a", Some("together"), None), "chat-a-together");
}
