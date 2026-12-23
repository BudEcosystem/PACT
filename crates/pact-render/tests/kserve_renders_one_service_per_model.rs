//! **KServe: one LLMInferenceService for one pool, or for a prompt-reading
//! pool beside an answer-writing one** (docs/102 §9.3, plan §8.4).
//!
//! What is held: one service for `chat-a`'s one pool; one service for
//! `chat-b-pd`'s two, the prompt-reading pool in its `prefill` section; a
//! unit of two pods as `template` and `worker`, its group sized by its
//! pipeline axis; the pod specs at a PodSpec's root with the container named
//! as KServe's presets name theirs; KServe's fetching off and the model named
//! as the record spells it; no `scaling` anywhere and the autoscaler listed
//! as turned off; an api the record does not spell refused, naming it; pools
//! of another shape as several services, which only the walker joins.
//!
//! Goldens: `tests/golden/kserve/{chat-a,chat-b-pd}.yaml` (bless with
//! `PACT_BLESS=1`; the revision label written `REVISION`).
//!
//! Mutations, measured (each in `crates/pact-render/src/targets/kserve.rs`):
//! - the two-unit `match` arm deleted (every unit its own service):
//!   `two_pools_one_of_them_reading_prompts_render_as_one_service` fails;
//! - the api check's condition replaced by `false`:
//!   `an_api_the_record_does_not_spell_is_refused_by_name` fails;
//! - `w.disabled(AUTOSCALER)` deleted: every render is refused by the
//!   harness (`serving/a-co-writer-left-writing`), and
//!   `chat_a_renders_as_one_service` fails;
//! - the container rename in `pod` deleted:
//!   `chat_a_renders_as_one_service` fails (container `engine`);
//! - `heterogeneous` returning `None` at once:
//!   `a_unit_of_several_members_is_refused` fails;
//! - the worker's probes kept in `pod`:
//!   `a_unit_of_two_pods_is_a_template_and_a_worker` fails;
//! - `group_size` returning early: `a_group_kserve_would_size_otherwise_is_refused`
//!   fails;
//! - the clock written into `storageInitializer.enabled`:
//!   `the_same_deployment_renders_to_the_same_bytes` fails;
//! - the walker check for several services replaced by `false`:
//!   `several_services_are_joined_only_by_the_walker` fails.

mod support;

use std::path::Path;

use pact_loader::serving::Checked;
use pact_render::harness::CO_WRITER;
use pact_render::record::CANNOT_CARRY;
use pact_render::{Body, Lock, Piece, RenderSet, Rendered, ResolvedDeployment, TargetRecord, yaml};
use serde_json::Value;
use support::*;

fn kserve(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "kserve").expect("records/render-targets/kserve.yaml")
}

fn site(rd: &ResolvedDeployment) -> Vec<Piece> {
    rd.cluster.profile.as_ref().map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect()).unwrap_or_default()
}

fn on_kserve(c: &Checked, d: &str, record: TargetRecord, profile: Option<Vec<Piece>>) -> (RenderSet, Lock) {
    let (rd, lock) = compile(c, d);
    let profile = profile.unwrap_or_else(|| site(&rd));
    let r = pact_render::renderer("kserve").expect("kserve is built in");
    (render(&rd, &lock, &[request("kserve", r, record, None)], &profile), lock)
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

fn golden(name: &str, t: &Rendered, lock: &Lock) {
    let text = yaml::emit_all(&manifests(t)).replace(&lock.short(), "REVISION");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/kserve").join(format!("{name}.yaml"));
    if std::env::var_os("PACT_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} (bless with PACT_BLESS=1)", path.display()));
    assert_eq!(text, want, "{} differs; bless with PACT_BLESS=1 after reviewing", path.display());
}

fn at<'v>(v: &'v Value, dotted: &str) -> &'v Value {
    dotted.split('.').fold(v, |here, k| match k.parse::<usize>() {
        Ok(i) => &here[i],
        Err(_) => &here[k],
    })
}

/// Every key anywhere in `v`.
fn keys(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => m.iter().for_each(|(k, x)| {
            out.push(k.clone());
            keys(x, out);
        }),
        Value::Array(a) => a.iter().for_each(|x| keys(x, out)),
        _ => {}
    }
}

#[test]
fn chat_a_renders_as_one_service() {
    let c = example();
    let (set, lock) = on_kserve(&c, "chat-a", kserve(&c), None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.len(), 1);
    let v = &manifests(t)[0];
    assert_eq!(v["apiVersion"], "serving.kserve.io/v1alpha2", "build 0.21");
    assert_eq!(v["kind"], "LLMInferenceService");
    assert_eq!(at(v, "metadata.name"), "chat-a");
    assert_eq!(at(v, "spec.model.name"), "chat-model-a");
    assert_eq!(at(v, "spec.storageInitializer.enabled"), false, "the pod mounts the weights");
    assert_eq!(at(v, "spec.replicas"), 1);
    assert_eq!(at(v, "spec.parallelism.tensor"), 1);
    assert_eq!(at(v, "spec.template.containers.0.name"), "main", "replaces the preset's container");
    assert!(at(v, "spec.template.spec").is_null() && at(v, "spec.template.metadata").is_null(), "template is a PodSpec");
    assert_eq!(at(v, "spec.labels")["pact/pool"], "together");
    let mut all = Vec::new();
    keys(v, &mut all);
    assert!(!all.iter().any(|k| k == "scaling" || k == "router"), "{all:?}");
    assert!(t.disabled_co_writers.iter().any(|w| w.name == "autoscaler" && w.how == "omitted"));
    golden("chat-a", t, &lock);
}

#[test]
fn two_pools_one_of_them_reading_prompts_render_as_one_service() {
    let c = example();
    let (set, lock) = on_kserve(&c, "chat-b-pd", kserve(&c), None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.len(), 1, "one service");
    let v = &manifests(t)[0];
    assert_eq!(at(v, "spec.labels")["pact/pool"], "writers", "the main workload writes answers");
    assert_eq!(at(v, "spec.prefill.labels")["pact/pool"], "readers", "the prefill section reads prompts");
    assert_eq!(at(v, "spec.prefill.template.containers.0.name"), "main");
    assert_eq!(at(v, "spec.prefill.parallelism.tensor"), 2);
    let op = t.ops.iter().find(|o| o.phase == pact_render::Phase::Build).unwrap();
    assert_eq!(op.disturbs.len(), 2, "the build op disturbs both units");
    assert!(t.carried.iter().any(|x| x.path == "hand-offs.kv.on-failure" && x.by == Piece::Walker), "the hand-off is the walker's");
    golden("chat-b-pd", t, &lock);
}

#[test]
fn an_api_the_record_does_not_spell_is_refused_by_name() {
    let c = example();
    let (set, _) = on_kserve(&c, "picture", kserve(&c), None);
    let t = &set.targets[0];
    let r = t.refusals.iter().find(|r| r.path.as_deref() == Some("route.api")).unwrap_or_else(|| panic!("{:#?}", t.refusals));
    assert_eq!(r.rule, CANNOT_CARRY);
    assert!(r.fact.contains("this target serves no 'images' api"), "{}", r.fact);
}

#[test]
fn several_services_are_joined_only_by_the_walker() {
    let c = example();
    let mut record = kserve(&c);
    record.spellings.remove("work-kinds");
    let (set, _) = on_kserve(&c, "chat-b-pd", record.clone(), Some(every_piece()));
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let names: Vec<&str> = t.objects.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["chat-b-pd-readers", "chat-b-pd-writers"]);

    let no_walker: Vec<Piece> = every_piece().into_iter().filter(|p| *p != Piece::Walker).collect();
    let (set, _) = on_kserve(&c, "chat-b-pd", record, Some(no_walker));
    let t = &set.targets[0];
    assert!(t.refusals.iter().any(|r| r.fact.contains("2 LLMInferenceServices") && r.fact.contains("walker")), "{:#?}", t.refusals);
}

/// `examples/serving` with requests R-S5-1 and R-S5-2 applied (see
/// `lws_renders_a_unit_as_one_group.rs`).
fn pp2_tree() -> Checked {
    tree("kserve-pp2", |_| {})
}

/// `examples/serving` with R-S5-1 and R-S5-2 applied, then `edit`.
fn tree(label: &str, edit: impl Fn(&Path)) -> Checked {
    let dir = fresh(label);
    copy_tree(&repo().join("examples/serving"), &dir);
    let engine = dir.join("engines/token-engine-a.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    if !text.contains("port:coordination") {
        let text = text.replace("\"var:leader-port\"", "\"port:coordination\"").replace(
            "  metrics: {number: 9400, serves: [metrics]}\n",
            "  metrics: {number: 9400, serves: [metrics]}\n  coordination: {number: 29500, serves: [control]}\n",
        );
        std::fs::write(&engine, text).unwrap();
    }
    let cluster = dir.join("clusters/site-b/cluster.yaml");
    let text = std::fs::read_to_string(&cluster).unwrap();
    if !text.lines().any(|l| l.starts_with("profile:")) {
        std::fs::write(&cluster, format!("{text}profile: site\n")).unwrap();
    }
    edit(&dir);
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

#[test]
fn a_unit_of_two_pods_is_a_template_and_a_worker() {
    let c = pp2_tree();
    let (set, _) = on_kserve(&c, "chat-pp2", kserve(&c), None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let v = &manifests(t)[0];
    assert_eq!(at(v, "spec.parallelism.pipeline"), 2, "KServe sizes the group from it");
    assert_eq!(at(v, "spec.parallelism.tensor"), 4);
    let worker: Vec<&str> = at(v, "spec.worker.containers.0.args").as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(worker.contains(&"$(LWS_WORKER_INDEX)") && worker.contains(&"--headless"), "{worker:?}");
    let leader: Vec<&str> = at(v, "spec.template.containers.0.args").as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(!leader.contains(&"--headless"), "{leader:?}");
    assert!(at(v, "spec.template.containers.0.readinessProbe").is_object());
    assert!(at(v, "spec.worker.containers.0.readinessProbe").is_null(), "a headless worker answers no probe");
}

#[test]
fn a_group_kserve_would_size_otherwise_is_refused() {
    let c = pp2_tree();
    let mut record = kserve(&c);
    if let Some(axes) = record.spellings.get_mut("axes") {
        axes.get_mut("pp").unwrap().remove("sizes-group");
    }
    let (set, _) = on_kserve(&c, "chat-pp2", record, None);
    let t = &set.targets[0];
    let r = t.refusals.iter().find(|r| r.path.as_deref() == Some("pools.stages.unit")).unwrap_or_else(|| panic!("{:#?}", t.refusals));
    assert!(r.fact.contains("spans 2 machines") && r.fact.contains("pipeline"), "{}", r.fact);
}

#[test]
fn the_scaling_section_is_never_written_and_its_autoscaler_is_listed_off() {
    let c = example();
    let names: Vec<String> = c.catalogue().deployments().unwrap().keys().cloned().collect();
    for d in names {
        let (set, _) = on_kserve(&c, &d, kserve(&c), Some(every_piece()));
        let t = &set.targets[0];
        assert!(!t.refusals.iter().any(|r| r.rule == CO_WRITER), "{d}: {:#?}", t.refusals);
        for v in manifests(t) {
            let mut all = Vec::new();
            keys(&v, &mut all);
            assert!(!all.iter().any(|k| k == "scaling"), "{d}");
        }
    }
}

#[test]
fn a_unit_of_several_members_is_refused() {
    let c = tree("kserve-members", |dir| {
        let engine = dir.join("engines/token-engine-a.yaml");
        let text = std::fs::read_to_string(&engine).unwrap().replacen(
            "\nparallel-axes:",
            "\nunit-members:\n  readers: {source: \"the engine's manual, prompt-reading members (illustrative)\", cadence: request}\n  writers: {source: \"the engine's manual, answer-writing members (illustrative)\", cadence: step}\nparallel-axes:",
            1,
        );
        std::fs::write(&engine, text).unwrap();
        let d = dir.join("deployments/chat-pp2/deployment.yaml");
        let text = std::fs::read_to_string(&d).unwrap().replace(
            "      fails-as: unit\n",
            "      fails-as: unit\n      members:\n        readers: {runs: [read-prompt], pods: 1, devices-per-pod: 4}\n        writers: {runs: [write-answer], pods: 1, devices-per-pod: 4}\n",
        );
        std::fs::write(&d, text).unwrap();
    });
    let (set, _) = on_kserve(&c, "chat-pp2", kserve(&c), None);
    let t = &set.targets[0];
    let r = t.refusals.iter().find(|r| r.path.as_deref() == Some("pools.stages")).unwrap_or_else(|| panic!("{:#?}", t.refusals));
    assert_eq!(r.rule, CANNOT_CARRY);
    assert!(r.fact.contains("unit of members") && r.fact.contains("one pod spec for its leader"), "{}", r.fact);
}

#[test]
fn the_same_deployment_renders_to_the_same_bytes() {
    let once = || {
        let c = example();
        let (set, _) = on_kserve(&c, "chat-b-pd", kserve(&c), None);
        (serde_json::to_string(&set.to_json()).unwrap(), yaml::emit_all(&manifests(&set.targets[0])))
    };
    assert_eq!(once(), once());
}
