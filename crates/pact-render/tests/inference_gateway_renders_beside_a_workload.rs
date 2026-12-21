//! **The inference gateway beside a workload target** (docs/102 §9.3, plan
//! §8.5, §5.6): `chat-b-pd` — prompts read on `readers`, answers written on
//! `writers`, the cache handed between them — rendered with a workload target
//! in the same set.
//!
//! - The gateway target writes one InferencePool for the pool a request starts
//!   at, its endpoint picker's configuration (a prefill and a decode profile,
//!   each keeping its members by the role label its work kind spells, the
//!   scorers weighted, one stage per call of the walker, the prefill stage
//!   when a call names none), the picker itself (a Deployment reading that
//!   configuration and the Service the pool names), and an HTTPRoute to it;
//!   the five objects are held to reviewed golden files
//!   (`tests/golden/inference_gateway/chat-b-pd/`, blessed with
//!   `PACT_BLESS=1`).
//! - The role labels its picker filters on reach the workload target's pods
//!   (rendered first, its `wanted_pod_labels` given to the workload slice).
//! - The step from reading to writing, the cache's hand-off and the answer are
//!   carried by the walker, which stands where the target's own per-pod proxy
//!   would.
//! - `observe()` reads back each pool at the locked revision, its role, the
//!   failure mode and the scorers' weights.
//! - The same deployment renders to byte-identical objects twice.
//!
//! The workload target is the test renderer of `support/probe.rs`, writing
//! one pod template per pool with every label asked of it; the LeaderWorkerSet
//! target is held to the same at integration.
//!
//! Mutations, measured (each made in `targets/inference_gateway.rs`, seen to
//! fail the test named, and undone):
//! - the `want_pod_label` call removed: the readers' pod template has no role
//!   label, and `the_role_labels_reach_the_workload_pods` fails;
//! - the walked step read instead of carried by the walker:
//!   `the_hand_off_is_the_walkers` fails;
//! - the picker's Deployment and Service not written:
//!   `the_picker_the_pool_names_is_rendered_and_reads_its_configuration`
//!   fails; with the deployment's label on the picker's pods, it fails at
//!   its last assertion;
//! - the walked handler's refusal folded away:
//!   `a_walked_route_without_a_handler_of_one_stage_per_call_is_refused` fails;
//! - every scorer weighted 1: `chat_b_pd_renders_to_its_golden_objects`,
//!   `the_picker_has_a_profile_per_stage_and_a_plugin_per_chooser` and
//!   `observe_reads_back_what_was_written` fail (`prefix-hit` weighs 4);
//! - `observe()` reading no role: `observe_reads_back_what_was_written` fails;
//! - a step inside one pool treated as crossing pools (carried by the walker
//!   because the resolved deployment marks it walked):
//!   `a_single_pool_route_is_selected_by_its_pool` fails;
//! - the picker's plugins written in the order of a `HashSet`:
//!   `the_same_deployment_renders_byte_identical_twice` and the golden test
//!   fail.

mod support;

use std::path::PathBuf;

use pact_render::{Body, Lock, Mode, Phase, Piece, RenderSet, Slice, TargetKind, TargetRecord, Writer, kube, launch, names, yaml};
use serde_json::json;
use support::probe::{Probe, RECORD};
use support::*;

fn gateway_record() -> TargetRecord {
    let text = std::fs::read_to_string(repo().join("examples/serving/records/render-targets/llm-d.yaml")).unwrap();
    record("llm-d", &text)
}

fn gateway() -> &'static dyn pact_render::Renderer {
    pact_render::renderer("inference-gateway").expect("the inference gateway is built in")
}

/// A workload target that writes one pod template per pool, with the
/// standard labels and every label a gateway asked for.
fn pods(s: &Slice, lock: &Lock, _: Mode, w: &mut Writer) {
    for pool in &s.resolved.pools {
        let name = names::object_name(s.record, &s.resolved.deployment, Some(&pool.name), None);
        let mut d = w.draft("workload", &name);
        w.set(&mut d, "replicas", &[], json!(1));
        w.set(&mut d, "scaler-off", &[], json!("true"));
        let a = launch::assemble(s.resolved, pool, s.record, s.substrate);
        let labels = names::pod_labels(s.resolved, lock, &pool.name, &s.wanted_pod_labels);
        let pod = kube::pod_template(w, &kube::PodTemplate { rd: s.resolved, pool, launch: &a, role: kube::Role::Leader, class: None, labels: &labels });
        w.put(&mut d, "pod-template", &[], pod);
        let id = w.finish(d, "workload", &name, &format!("{name}.yaml"));
        w.op(&id, Phase::Build, vec![]);
    }
}

static WORKLOAD: Probe = Probe {
    id: "probe",
    kind: TargetKind::Workload,
    modes: &[Mode::Native],
    script: pods,
};

/// `chat-b-pd` rendered with the workload target first in the set and the
/// gateway second, as `--target pods --target llm-d` would.
fn rendered(deployment: &str) -> RenderSet {
    let (rd, lock) = compile(&example(), deployment);
    let set = [
        request("pods", &WORKLOAD, record("pods", RECORD), Some(Mode::Native)),
        request("llm-d", gateway(), gateway_record(), None),
    ];
    render(&rd, &lock, &set, &every_piece())
}

fn target<'a>(set: &'a RenderSet, name: &str) -> &'a pact_render::Rendered {
    set.targets.iter().find(|t| t.target == name).unwrap_or_else(|| panic!("no target {name}"))
}

fn manifest(o: &pact_render::Object) -> &serde_json::Value {
    match &o.body {
        Body::Manifest(v) => v,
        Body::Text { .. } => panic!("{} is text", o.id),
    }
}

fn golden(dir: &str) -> PathBuf {
    repo().join("crates/pact-render/tests/golden/inference_gateway").join(dir)
}

/// Compare `text` with the golden file `name`, or write it under
/// `PACT_BLESS=1`. The revision label is the lock's digest, which moves with
/// every record of the catalogue; it is written `<revision>` here.
fn holds_to(dir: &PathBuf, name: &str, text: &str, revision: &str) {
    let text = text.replace(revision, "<revision>");
    let path = dir.join(name);
    if std::env::var_os("PACT_BLESS").is_some() {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (bless with PACT_BLESS=1)", path.display()));
    assert_eq!(text, want, "{name} differs from its golden file");
}

#[test]
fn chat_b_pd_renders_to_its_golden_objects() {
    let set = rendered("chat-b-pd");
    let t = target(&set, "llm-d");
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Native);
    let kinds: Vec<&str> = t.objects.iter().map(|o| o.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["ConfigMap", "Deployment", "Service", "HTTPRoute", "InferencePool"],
        "the ConfigMap and the picker are built, then the pool and its route shift traffic"
    );
    let dir = golden("chat-b-pd");
    for o in &t.objects {
        holds_to(&dir, &o.file, &yaml::emit(manifest(o)), &set.revision);
        // The picker's configuration as the picker reads it, for review.
        if let Some(text) = manifest(o).pointer("/data/epp-config.yaml").and_then(|v| v.as_str()) {
            holds_to(&dir, "epp-config.yaml", text, &set.revision);
        }
    }
    // The ops: build the picker and its configuration; shift the pool and route.
    let ops: Vec<(Phase, &str)> = t.ops.iter().map(|o| (o.phase, o.object.rsplit('/').nth(1).unwrap_or(""))).collect();
    assert_eq!(
        ops,
        [(Phase::Build, "ConfigMap"), (Phase::Build, "Deployment"), (Phase::Build, "Service"), (Phase::Shift, "HTTPRoute"), (Phase::Shift, "InferencePool")]
    );
}

#[test]
fn the_picker_has_a_profile_per_stage_and_a_plugin_per_chooser() {
    let set = rendered("chat-b-pd");
    let t = target(&set, "llm-d");
    let cm = t.objects.iter().find(|o| o.kind == "ConfigMap").unwrap();
    let text = manifest(cm)["data"]["epp-config.yaml"].as_str().unwrap().to_string();
    let span = pact_diag::Span::whole_file("epp-config.yaml");
    let picker = pact_doc::parse_yaml(&text, &span.file).unwrap().to_json();
    assert_eq!(picker["kind"], "EndpointPickerConfig");
    let profiles: Vec<&str> = picker["schedulingProfiles"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(profiles, ["readers", "writers"]);
    let refs = |i: usize| -> Vec<(String, Option<f64>)> {
        picker["schedulingProfiles"][i]["plugins"].as_array().unwrap().iter().map(|r| (r["pluginRef"].as_str().unwrap().to_string(), r["weight"].as_f64())).collect()
    };
    // kv-transfer-cost chooses among the writers only (`at: writers`);
    // prefix-hit weighs 4 (kv-tiers@1), load the unwritten 1.
    assert_eq!(
        refs(0),
        [("readers-members".into(), None), ("load".into(), Some(1.0)), ("prefix-hit".into(), Some(4.0))]
    );
    assert_eq!(
        refs(1),
        [("writers-members".into(), None), ("kv-transfer-cost".into(), Some(1.0)), ("load".into(), Some(1.0)), ("prefix-hit".into(), Some(4.0))]
    );
    let plugin = |name: &str| picker["plugins"].as_array().unwrap().iter().find(|p| p["name"] == name).cloned().unwrap_or_else(|| panic!("no plugin {name}"));
    assert_eq!(plugin("readers-members")["parameters"]["matchLabels"], json!({"llm-d.ai/role": "prefill"}));
    assert_eq!(plugin("writers-members")["parameters"]["matchLabels"], json!({"llm-d.ai/role": "decode"}));
    // The walker asks for one stage per call, naming its profile; a call that
    // names none is the first stage's.
    let handler = plugin("header-profile-handler");
    assert_eq!(handler["parameters"]["headerName"], "x-llm-d-epp-profile");
    assert_eq!(handler["parameters"]["defaultProfile"], "readers");
    assert!(picker["plugins"].as_array().unwrap().iter().all(|p| p["type"] != "disagg-profile-handler"));
    assert_eq!(plugin("kv-transfer-cost")["type"], "topology-affinity-scorer");
    assert_eq!(plugin("topology-extractor")["type"], "topology-extractor", "what the scorer reads is configured beside it");
    // `admits: {memory-under: 0.9}`: the picker's flow control gated on memory.
    let admits = plugin("admits-memory-under");
    assert_eq!(admits["type"], "utilization-detector");
    assert_eq!(admits["parameters"]["kvCacheUtilThreshold"], json!(0.9));
    assert_eq!(picker["flowControl"]["saturationDetector"]["pluginRef"], "admits-memory-under");
    assert_eq!(picker["featureGates"], json!(["flowControl"]));
}

#[test]
fn the_role_labels_reach_the_workload_pods() {
    let set = rendered("chat-b-pd");
    let gw = target(&set, "llm-d");
    let wanted: Vec<(&str, &str, &str)> = gw.wanted_pod_labels.iter().map(|l| (l.pool.as_str(), l.key.as_str(), l.value.as_str())).collect();
    assert_eq!(wanted, [("readers", "llm-d.ai/role", "prefill"), ("writers", "llm-d.ai/role", "decode")]);
    let pods = target(&set, "pods");
    for (pool, role) in [("readers", "prefill"), ("writers", "decode")] {
        let o = pods.objects.iter().find(|o| o.name.ends_with(pool)).unwrap_or_else(|| panic!("no workload for {pool}"));
        let labels = &manifest(o)["spec"]["template"]["metadata"]["labels"];
        assert_eq!(labels["llm-d.ai/role"], role, "{pool}'s pods carry the label the picker keeps them by: {labels}");
        assert_eq!(labels["pact/pool"], pool);
    }
    // The pool selects the deployment's pods; the profiles tell them apart.
    let pool = gw.objects.iter().find(|o| o.kind == "InferencePool").unwrap();
    assert_eq!(manifest(pool)["spec"]["selector"]["matchLabels"], json!({"pact/deployment": "chat-b-pd"}));
}

#[test]
fn the_hand_off_is_the_walkers() {
    let set = rendered("chat-b-pd");
    let t = target(&set, "llm-d");
    let carried: Vec<(&str, Piece)> = t.carried.iter().map(|c| (c.path.as_str(), c.by)).collect();
    for path in ["route.then.read-prompt->write-answer", "hand-offs.kv", "route.answers-from"] {
        assert!(carried.contains(&(path, Piece::Walker)), "{path} is carried by the walker: {carried:?}");
    }
    assert!(!carried.iter().any(|(p, _)| *p == "hand-offs.reload"), "the reload from the kept cache is not a step the picker chooses for");
    // What it reads: the route's start, its choosers, its admission and its
    // failure mode, and nothing it carries.
    for path in ["route.starts-at", "route.chooses-by.load", "route.chooses-by.kv-transfer-cost.at", "route.admits.memory-under", "route.when-the-picker-is-down"] {
        assert!(t.reads.iter().any(|r| r == path), "{path} is read: {:?}", t.reads);
    }
    assert!(!t.reads.iter().any(|r| r.starts_with("route.then")), "{:?}", t.reads);
}

#[test]
fn observe_reads_back_what_was_written() {
    let (rd, lock) = compile(&example(), "chat-b-pd");
    let set = render(&rd, &lock, &[request("llm-d", gateway(), gateway_record(), None)], &every_piece());
    let t = &set.targets[0];
    let seen = gateway().observe(&t.objects, &gateway_record());
    /// unit, revision, role, failure mode
    type Seen<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);
    let units: Vec<Seen> = seen
        .units
        .iter()
        .map(|u| (u.unit.as_str(), u.revision.as_deref(), u.role.as_deref(), u.mode.as_deref()))
        .collect();
    let rev = lock.short();
    assert_eq!(
        units,
        [
            ("chat-b-pd#pool/readers/unit", Some(rev.as_str()), Some("prefill"), Some("FailClose")),
            ("chat-b-pd#pool/writers/unit", Some(rev.as_str()), Some("decode"), Some("FailClose")),
        ]
    );
    let weights: Vec<(&str, f64)> = seen.split_shares.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert!(weights.contains(&("chat-b-pd-readers/readers/prefix-hit", 4.0)), "{weights:?}");
    assert!(weights.contains(&("chat-b-pd-readers/writers/kv-transfer-cost", 1.0)), "{weights:?}");
    assert!(!weights.iter().any(|(k, _)| k.ends_with("/readers/kv-transfer-cost")), "{weights:?}");
    assert!(seen.co_writers.is_empty(), "the target has no controller of its own that writes what it renders");
}

#[test]
fn a_single_pool_route_is_selected_by_its_pool() {
    // chat-a: one pool runs both works; no role labels, one profile.
    let set = rendered("chat-a");
    let t = target(&set, "llm-d");
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert!(t.wanted_pod_labels.is_empty(), "{:?}", t.wanted_pod_labels);
    let pool = t.objects.iter().find(|o| o.kind == "InferencePool").unwrap();
    let spec = &manifest(pool)["spec"];
    assert_eq!(spec["selector"]["matchLabels"], json!({"pact/deployment": "chat-a", "pact/pool": "together"}));
    assert_eq!(spec["targetPorts"], json!([{"number": 8000}]));
    assert_eq!(spec["appProtocol"], "http");
    let route = t.objects.iter().find(|o| o.kind == "HTTPRoute").unwrap();
    assert_eq!(manifest(route)["spec"]["rules"][0]["matches"][0]["path"], json!({"type": "PathPrefix", "value": "/v1/chat/completions"}));
    assert_eq!(manifest(route)["spec"]["rules"][0]["backendRefs"][0], json!({"group": "inference.networking.k8s.io", "kind": "InferencePool", "name": "chat-a-together"}));
    // Both works run in one engine: the gateway sends the request to one
    // member, which runs the step itself.
    assert!(t.reads.iter().any(|r| r.starts_with("route.then.read-prompt->write-answer")), "{:?}", t.reads);
    assert!(t.carried.is_empty(), "{:?}", t.carried);
}

#[test]
fn the_same_deployment_renders_byte_identical_twice() {
    let a = rendered("chat-b-pd");
    let b = rendered("chat-b-pd");
    assert_eq!(serde_json::to_string(&a.to_json()).unwrap(), serde_json::to_string(&b.to_json()).unwrap());
    let t = target(&a, "llm-d");
    let texts: Vec<String> = t.objects.iter().map(|o| yaml::emit(manifest(o))).collect();
    let again: Vec<String> = target(&b, "llm-d").objects.iter().map(|o| yaml::emit(manifest(o))).collect();
    assert_eq!(texts, again);
}

#[test]
fn a_walked_route_without_a_handler_of_one_stage_per_call_is_refused() {
    let text = std::fs::read_to_string(repo().join("examples/serving/records/render-targets/llm-d.yaml")).unwrap();
    let line = text.lines().find(|l| l.trim_start().starts_with("walked-handler:")).expect("the record spells the walked handler").to_string();
    let text = text.replace(&format!("{line}\n"), "");
    let (rd, lock) = compile(&example(), "chat-b-pd");
    let set = render(&rd, &lock, &[request("llm-d", gateway(), record("llm-d", &text), None)], &every_piece());
    let t = &set.targets[0];
    assert!(t.refusals.iter().any(|r| r.wanted.contains("walked-handler")), "{:#?}", t.refusals);
}

#[test]
fn the_picker_the_pool_names_is_rendered_and_reads_its_configuration() {
    let set = rendered("chat-b-pd");
    let t = target(&set, "llm-d");
    let of = |kind: &str| t.objects.iter().find(|o| o.kind == kind).map(manifest).unwrap_or_else(|| panic!("no {kind}"));
    let pool = of("InferencePool");
    let svc = of("Service");
    let dep = of("Deployment");
    let cm = of("ConfigMap");
    let epp = pool["spec"]["endpointPickerRef"]["name"].as_str().unwrap();
    assert_eq!(svc["metadata"]["name"], epp, "the Service the pool names is rendered");
    assert_eq!(svc["spec"]["ports"][0]["port"], pool["spec"]["endpointPickerRef"]["port"]["number"]);
    assert_eq!(svc["spec"]["selector"], dep["spec"]["template"]["metadata"]["labels"], "the Service selects the picker's pods");
    let spec = &dep["spec"]["template"]["spec"];
    assert_eq!(spec["volumes"][0]["configMap"]["name"], cm["metadata"]["name"], "the picker mounts its configuration");
    let args: Vec<&str> = spec["containers"][0]["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    let after = |flag: &str| args[args.iter().position(|a| *a == flag).unwrap_or_else(|| panic!("{flag} in {args:?}")) + 1];
    assert_eq!(after("--pool-name"), pool["metadata"]["name"].as_str().unwrap());
    let file = after("--config-file");
    let mount = spec["containers"][0]["volumeMounts"][0]["mountPath"].as_str().unwrap();
    assert!(file.starts_with(mount) && cm["data"].get(file.rsplit('/').next().unwrap()).is_some(), "{file} is the mounted ConfigMap's file");
    // The picker's pods are not the pool's members: the pool selects by the
    // deployment, and they do not carry it.
    let selector = pool["spec"]["selector"]["matchLabels"].as_object().unwrap();
    let pod_labels = dep["spec"]["template"]["metadata"]["labels"].as_object().unwrap();
    assert!(!selector.iter().all(|(k, v)| pod_labels.get(k) == Some(v)), "the InferencePool would select its own picker");
}
