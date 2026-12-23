//! **KServe's LLMInferenceService** (docs/102 §9.3, plan §8.4): one service
//! for one pool, or for two when one of them only reads prompts.
//!
//! | Deployment | LLMInferenceService |
//! |---|---|
//! | one pool (one device-class group) | the service's main workload: `replicas`, `parallelism`, `labels`, `template` |
//! | a unit of several pods | `worker` beside `template`; KServe sizes the group from its parallelism, so the pool's pods must equal it |
//! | a second pool whose every work kind the record puts in `prefill` | the `prefill` section of the same service |
//! | any other shape of pools | one service per pool and group, with what passes between them carried by the walker — or refused where the site runs none |
//! | the pool's model | `model.name`, and `model.uri` as the record spells the model; KServe's own fetching turned off, the pod mounting the weights |
//! | `route.api` | refused when the record spells no such api |
//!
//! The router is not written: what picks a pod is a gateway target's, or the
//! walker's. The `scaling` section is never written, so KServe's autoscalers
//! are off, and the record's `autoscaler` co-writer is listed as such.
//!
//! **Versions** (plan §5.2): every slot that a KServe version could move has
//! one alternative per version range in the record, and the object entry —
//! hence `apiVersion` — is chosen by the `service-object` slot, so the same
//! deployment renders to v1alpha1 or v1alpha2 by `build.version` alone, and a
//! version no alternative admits is refused naming the slot.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{FieldFact, PoolNode};
use serde_json::{Value, json};

use crate::contract::*;
use crate::harness::{CarrierRow, carriers, matches, piece_carries};
use crate::kube::{self, CONTAINER, PodTemplate, Role};
use crate::launch::{self, Assembled};
use crate::names::{self, REVISION, UNIT};
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::{Draft, Writer};

/// The KServe LLMInferenceService renderer.
pub struct Kserve;

/// Every slot of its own record this renderer writes through: the service's,
/// and the substrate's pod slots, which the record re-places at a PodSpec's
/// root.
const SLOTS: [&str; 40] = [
    "pod-node-selector",
    "container-command",
    "container-startup-path",
    "container-startup-port",
    "service-object",
    "model-name",
    "model-uri",
    "storage-initializer",
    "replicas",
    "parallelism",
    "workload-label",
    "template",
    "worker",
    "prefill-replicas",
    "prefill-parallelism",
    "prefill-label",
    "prefill-template",
    "ready",
    "pod-containers",
    "container-name",
    "container-image",
    "container-args",
    "container-env",
    "env-name",
    "env-value",
    "container-ports",
    "port-name",
    "port-number",
    "container-device-limit",
    "container-readiness-path",
    "container-readiness-port",
    "container-liveness-path",
    "container-liveness-port",
    "container-mounts",
    "mount-name",
    "mount-path",
    "pod-volumes",
    "volume-name",
    "volume-host-path",
    "volume-claim",
];

/// The substrate's pod slots written where the record re-places them and a
/// deployment, its engine or its cluster asks for what they hold; the
/// harness refuses, by name, one that is asked for and not listed.
const OPTIONAL: [&str; 28] = [
    "container-limit",
    "container-before-stop",
    "pod-stop-seconds",
    "container-image-pull",
    "pod-image-secrets",
    "image-secret-name",
    "env-field",
    "env-secret",
    "env-secret-key",
    "container-probe-grpc-port",
    "container-probe-tcp-port",
    "container-probe-every",
    "container-probe-timeout",
    "container-probe-failures",
    "container-probe-delay",
    "container-request",
    "container-capabilities",
    "container-user",
    "pod-runtime-class",
    "pod-tolerations",
    "toleration-key",
    "toleration-operator",
    "toleration-value",
    "toleration-effect",
    "mount-sub-path",
    "volume-memory-medium",
    "volume-memory-size",
    "volume-config-map",
];

/// The record's co-writer turned off by leaving `scaling` out.
const AUTOSCALER: &str = "autoscaler";

/// Under a workload, the section that turns the autoscaler on (read from
/// kserve `pkg/apis/serving/v1alpha1/llm_inference_service_types.go:158`);
/// read back by `observe` only, never written.
const SCALING: &str = "scaling";

/// The pieces of `pact` tried, in order, for a field the objects do not hold.
const PIECES: [Piece; 5] = [Piece::Walker, Piece::Gateway, Piece::EngineAgent, Piece::Controller, Piece::Observer];

/// The slots of one section of a service: the main workload or `prefill`.
struct Section {
    replicas: &'static str,
    parallelism: &'static str,
    label: &'static str,
    template: &'static str,
    worker: &'static str,
    role: &'static str,
}

const MAIN: Section =
    Section { replicas: "replicas", parallelism: "parallelism", label: "workload-label", template: "template", worker: "worker", role: "main" };

/// The `prefill` section. Its worker slot is not in the record (no example
/// writes it), so a multi-node prefill pool is refused naming it.
const PREFILL: Section = Section {
    replicas: "prefill-replicas",
    parallelism: "prefill-parallelism",
    label: "prefill-label",
    template: "prefill-template",
    worker: "prefill-worker",
    role: "prefill",
};

impl Renderer for Kserve {
    fn id(&self) -> &'static str {
        "kserve"
    }

    fn version(&self) -> u32 {
        2
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        let mut missing: Vec<Refusal> = SLOTS
            .iter()
            .filter(|s| !record.slots.contains_key(**s))
            .map(|s| lacks(record, &format!("slot '{s}'"), &format!("`slots.{s}`")))
            .collect();
        if record.co_writer(AUTOSCALER).is_none() {
            missing.push(lacks(record, &format!("co-writer '{AUTOSCALER}'"), &format!("`co-writers.{AUTOSCALER}`")));
        }
        // Every object entry a version selects is listed.
        let objects: BTreeSet<String> =
            record.slots.get("service-object").map(|alts| alts.iter().map(|a| a.path.clone()).collect()).unwrap_or_default();
        for o in objects.iter().filter(|o| !record.objects.contains_key(*o)) {
            missing.push(lacks(record, &format!("object '{o}'"), &format!("`objects.{o}`")));
        }
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Description {
            slots: SLOTS.iter().copied().chain(OPTIONAL.into_iter().filter(|s| record.slots.contains_key(*s))).map(str::to_string).collect(),
            objects: objects.into_iter().collect(),
            modes: self.modes().to_vec(),
            co_writers: vec![AUTOSCALER.to_string()],
        })
    }

    fn render(&self, s: &Slice, lock: &Lock, _mode: Mode, w: &mut Writer) {
        let rd = s.resolved;
        let mut said = Said::default();

        // An api the record does not spell is one this target serves not.
        if let Some(api) = &rd.route.api
            && s.record.spelling("apis", api, "served-at").is_none()
        {
            let spelled: Vec<String> = s.record.spellings.get("apis").map(|m| m.keys().map(|k| format!("'{k}'")).collect()).unwrap_or_default();
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("deployment '{}' answers the '{api}' api, and this target serves no '{api}' api", rd.deployment),
                    format!("a service that answers '{api}' requests"),
                    format!("{} spells the apis {}", s.record.file, if spelled.is_empty() { "none".to_string() } else { spelled.join(", ") }),
                    format!(
                        "Render this deployment on a target that serves '{api}', or add it under `spellings.apis` in {} with where it was read.",
                        s.record.file
                    ),
                )
                .on("route.api"),
            );
            said.refused.push("route.api".to_string());
        }

        // The units: one per pool and device-class group.
        let mut units: Vec<Unit> = Vec::new();
        for pool in rd.pools.iter().filter(|p| s.starts(p)) {
            if let Some(refused) = heterogeneous(w, rd, pool) {
                said.refused.push(refused);
                continue;
            }
            let several = pool.assignment.len() > 1;
            let groups: Vec<(Option<String>, Option<i64>)> = if pool.assignment.is_empty() {
                vec![(pool.engine.key.device_class.clone(), pool.replicas.as_ref().and_then(|r| r.at_least))]
            } else {
                pool.assignment
                    .iter()
                    .map(|g| (Some(g.class.clone()), g.members_at_least.or_else(|| pool.replicas.as_ref().and_then(|r| r.at_least))))
                    .collect()
            };
            let prefill_only = !pool.runs.is_empty()
                && pool.runs.iter().all(|wk| {
                    rd.work(wk).and_then(|x| x.kind.as_deref()).is_some_and(|k| s.record.spelling("work-kinds", k, "section") == Some(PREFILL.role))
                });
            for (class, replicas) in groups {
                units.push(Unit { pool, suffix: if several { class.clone() } else { None }, class, replicas, prefill_only });
            }
        }

        // The services: two units, one of them prompt-reading only, make one
        // service; any other shape one service per unit.
        let services: Vec<(&Unit, Option<&Unit>)> = match units.as_slice() {
            [a, b] if a.prefill_only != b.prefill_only => {
                if a.prefill_only {
                    vec![(b, Some(a))]
                } else {
                    vec![(a, Some(b))]
                }
            }
            _ => units.iter().map(|u| (u, None)).collect(),
        };
        if services.len() > 1 && !s.profile.contains(&Piece::Walker) {
            let pools: Vec<String> = units.iter().map(|u| format!("'{}'", u.pool.name)).collect();
            w.refuse(Refusal::new(
                CANNOT_CARRY,
                format!(
                    "deployment '{}' renders as {} LLMInferenceServices (pools {}), and only `pact`'s walker carries a request between them",
                    rd.deployment,
                    services.len(),
                    pools.join(", ")
                ),
                "a site whose profile runs the walker".to_string(),
                "this site runs no walker".to_string(),
                "Add `walker` to the cluster's profile `runs:`, or render on a target that holds every pool in one object.".to_string(),
            ));
        }

        let several = services.len() > 1;
        for (main, prefill) in &services {
            let name = if several {
                names::object_name(s.record, &rd.deployment, Some(&main.pool.name), main.suffix.as_deref())
            } else {
                names::object_name(s.record, &rd.deployment, None, None)
            };
            let Some(object) = w.slot("service-object").map(|p| p.path) else {
                return;
            };
            let mut d = w.draft(&object, &name);
            model(s, w, &mut d, main, *prefill);
            workload(s, lock, w, &mut d, main, &MAIN, &mut said);
            if let Some(p) = prefill {
                workload(s, lock, w, &mut d, p, &PREFILL, &mut said);
            }
            let id = w.finish(d, &object, &name, &format!("{name}.yaml"));
            let mut disturbs = vec![main.pool.unit.id.clone()];
            disturbs.extend(prefill.map(|p| p.pool.unit.id.clone()));
            w.op(&id, Phase::Build, disturbs);
            w.verify(&id, "ready", &[], "True");
        }
        if !services.is_empty() {
            w.disabled(AUTOSCALER);
        }

        for f in rd.fields.iter().filter(|f| f.path.starts_with("keeps.") && f.path.ends_with(".stale-at-most")) {
            // Nothing but the engine's own cache holds a kept entry here, so
            // it is never stale.
            if f.value.as_str() == Some("none") {
                said.written.insert(f.path.clone());
            }
        }
        w.wrote(crate::kube::writes(s));
        the_rest(s, w, &said);
    }

    /// Each section of each service (the main workload, `prefill`) read back
    /// as a unit: its unit label, pool (`pact/pool`), revision, the fence
    /// generation it was rendered under (`pact/generation`), whether the
    /// engine agent drained it (`pact/drained: yes`, never written by a
    /// renderer), its role and replicas, all from the section's workload
    /// labels. The service's ready replicas are reported per workload in its
    /// status (`Status.Workloads.Primary.ReadyReplicas`, read from kserve
    /// pkg/controller/v1alpha2/llmisvc/controller_int_test.go:196), but the
    /// v1alpha2 types file that names their JSON fields is pruned from the
    /// clone — unverified, so ready is left unknown, as are restarts.
    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice {
        let mut o = ObservedSlice::default();
        let kinds: BTreeSet<&str> = record.objects.values().map(|k| k.kind.as_str()).collect();
        let full = |slot: &str| record.slot(slot).ok().map(|p| p.full());
        let within = |slot: &str| record.slot(slot).ok().and_then(|p| p.within);
        let mut scaled = false;
        for ob in objects.iter().filter(|ob| kinds.contains(ob.kind.as_str())) {
            let Body::Manifest(v) = &ob.body else {
                continue;
            };
            for section in [&MAIN, &PREFILL] {
                let Some(labels) = within(section.label).and_then(|p| get(v, &p)) else {
                    continue;
                };
                let label = |k: &str| labels.get(k).and_then(Value::as_str).map(str::to_string);
                let replicas = full(section.replicas).and_then(|p| get(v, &p)).and_then(Value::as_i64);
                o.units.push(ObservedUnit {
                    unit: label(UNIT).unwrap_or_default(),
                    revision: names::stamped(v, Some(labels), REVISION),
                    role: Some(section.role.to_string()),
                    mode: Some(Mode::Native.word().to_string()),
                    drained: label(names::DRAINED).as_deref() == Some("yes"),
                    replicas,
                    pool: label(names::POOL),
                    generation: names::stamped(v, Some(labels), names::GENERATION).and_then(|g| g.parse().ok()),
                    ready: None,
                    restarts: None,
                    started_at: None,
                    rotations: None,
                });
                // The workload's own `scaling` beside its `replicas`.
                if let Some(at) = within(section.replicas)
                    && get(v, &format!("{at}.{SCALING}")).is_some()
                {
                    scaled = true;
                }
            }
        }
        o.units.sort_by(|a, b| (&a.unit, &a.role).cmp(&(&b.unit, &b.role)));
        if record.co_writer(AUTOSCALER).is_some() {
            let state = if scaled { CoWriterState::Enabled } else { CoWriterState::Disabled };
            o.co_writers.push((AUTOSCALER.to_string(), state));
        }
        o
    }
}

/// One pool's share of the service: a device-class group of it.
struct Unit<'a> {
    pool: &'a PoolNode,
    class: Option<String>,
    suffix: Option<String>,
    replicas: Option<i64>,
    prefill_only: bool,
}

/// What this render has decided about the fields.
#[derive(Default)]
struct Said {
    written: BTreeSet<String>,
    refused: Vec<String>,
    why_not: BTreeMap<String, String>,
}

/// A unit of members that differ is refused: a service has one pod spec per
/// role. Returns the pool's path when refused.
fn heterogeneous(w: &mut Writer, rd: &ResolvedDeployment, pool: &PoolNode) -> Option<String> {
    let prefix = format!("pools.{}", pool.name);
    let members = format!("{prefix}.unit.members");
    let written = rd.fields.iter().any(|f| matches(&members, &f.path) && f.origin != "absent-means");
    if pool.unit.members.len() <= 1 && !written {
        return None;
    }
    let names: Vec<String> = pool.unit.members.iter().map(|m| format!("'{}'", m.name)).collect();
    let names = if names.is_empty() { String::new() } else { format!(" ({})", names.join(", ")) };
    w.refuse(
        Refusal::new(
            CANNOT_CARRY,
            format!(
                "pool '{}' is a unit of members{names} that run different pods, and an LLMInferenceService has one pod spec for its leader and one for its workers",
                pool.name
            ),
            "a target that starts each member of one unit from its own pod template".to_string(),
            format!("{} has `template` and `worker` only", w.record().file),
            format!("Render pool '{}' on a target whose units hold several members, or make its unit one member.", pool.name),
        )
        .on(prefix.clone()),
    );
    Some(prefix)
}

/// The model the service serves: the main pool's first, as the record
/// spells where KServe knows it; KServe's own fetching turned off.
fn model(s: &Slice, w: &mut Writer, d: &mut Draft, main: &Unit, prefill: Option<&Unit>) {
    let pool = main.pool;
    let Some(m) = pool.models.first() else {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("pool '{}' loads no model, and an LLMInferenceService serves one", pool.name),
                "the model the pool serves, under `models:`".to_string(),
                String::new(),
                format!("Name the model pool '{}' loads.", pool.name),
            )
            .on(format!("pools.{}.models", pool.name)),
        );
        return;
    };
    if let Some(p) = prefill
        && p.pool.models.first() != Some(m)
    {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("pools '{}' and '{}' load different models, and one LLMInferenceService serves one model", p.pool.name, pool.name),
                "the prompt-reading and the answer-writing pool to load the same model".to_string(),
                String::new(),
                "Load the same model on both pools, or render them on a target that holds several models.".to_string(),
            )
            .on(format!("pools.{}.models", p.pool.name)),
        );
    }
    w.set(d, "model-name", &[], json!(m));
    match s.record.spelling("models", m, "uri") {
        Some(uri) => {
            w.set(d, "model-uri", &[], json!(uri));
        }
        None => w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!(
                    "model '{m}' of pool '{}' has no uri spelled in {}, and an LLMInferenceService names its model by one",
                    pool.name, s.record.file
                ),
                format!("`spellings.models.{m}.uri` in {}", s.record.file),
                {
                    let spelled: Vec<String> = s
                        .record
                        .spellings
                        .get("models")
                        .map(|ms| ms.iter().filter(|(_, v)| v.contains_key("uri")).map(|(k, _)| format!("'{k}'")).collect())
                        .unwrap_or_default();
                    if spelled.is_empty() {
                        format!("{} spells a uri for no model", s.record.file)
                    } else {
                        format!("{} spells a uri for {}", s.record.file, spelled.join(", "))
                    }
                },
                format!("Add where KServe knows '{m}' under `spellings.models` in {}.", s.record.file),
            )
            .on(format!("pools.{}.models", pool.name)),
        ),
    }
    w.set(d, "storage-initializer", &[], json!(false));
}

/// One section of a service from one unit: its replicas, parallelism, pod
/// labels, and the pod specs of its leader (and workers).
fn workload(s: &Slice, lock: &Lock, w: &mut Writer, d: &mut Draft, unit: &Unit, section: &Section, said: &mut Said) {
    let rd = s.resolved;
    let pool = unit.pool;
    let p = &pool.name;
    let prefix = format!("pools.{p}");
    let a = launch::assemble(rd, pool, s.record, s.substrate);
    for r in &a.refusals {
        w.refuse(r.clone());
    }
    let pods = pool.unit.pods.max(1);

    if s.counted_outside() {
        w.left_counts_out();
    } else if let Some(n) = unit.replicas {
        w.set(d, section.replicas, &[], json!(n));
        said.written.insert(format!("replicas.pools.{p}.at-least"));
    }
    for (axis, n) in &pool.unit.parallel {
        if let Some(key) = s.record.spelling("axes", axis, "key") {
            w.set(d, section.parallelism, &[key], json!(n));
        }
    }
    if pods > 1 {
        group_size(s, w, pool, pods);
    }
    if !names::every_pod_serves(pool) && names::wants_serving_only(p, &s.wanted_pod_labels) {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!(
                    "pool '{p}' spans {pods} machines a member and answers calls on the first alone, and a gateway target of this render asks for a label on the pods that answer calls only"
                ),
                "a label on the leader's pod and not on the workers'".to_string(),
                format!("an LLMInferenceService labels every pod of a section alike (`{}`)", section.label),
                format!("Render pool '{p}' beside the gateway on a target that labels the leader's pod alone."),
            )
            .on(format!("pools.{p}.unit.pods")),
        );
    }
    for (k, v) in names::pod_labels(rd, p, &s.wanted_pod_labels) {
        w.set(d, section.label, &[&k], json!(v));
    }
    let leader = pod(s, w, unit, &a, Role::Leader);
    let worker = (pods > 1).then(|| pod(s, w, unit, &a, Role::Worker));
    // One set of labels for the pods of both.
    let templates: Vec<&Value> = std::iter::once(&leader).chain(&worker).map(Draft::value).collect();
    let contents = names::contents(rd, lock, Some(pool), &templates);
    w.set(d, section.label, &[names::CONTENTS], json!(contents));
    w.put(d, section.template, &[], leader);
    if let Some(worker) = worker {
        w.put(d, section.worker, &[], worker);
    }

    // Which of the pool's fields the service holds.
    let engine = &pool.engine.name;
    let unspelled: BTreeSet<&str> = a.unspelled.iter().map(String::as_str).collect();
    for f in rd.fields.iter().filter(|f| matches(&prefix, &f.path)) {
        let rest = &f.path[prefix.len() + 1..];
        let why = if let Some(why) = a.unwritten(rest) {
            Some(why.to_string())
        } else if let Some(neutral) = rest.strip_prefix("settings.") {
            unspelled.contains(neutral).then(|| format!("engine '{engine}' spells no name for setting '{neutral}'"))
        } else if let Some(axis) = rest.strip_prefix("unit.parallel.") {
            s.record.spelling("axes", axis, "key").is_none().then(|| format!("{} spells no key under `parallelism` for axis '{axis}'", s.record.file))
        } else if rest == "unit.fails-as" {
            // A group of one pod fails as its pod; a multi-node group fails
            // as the record says KServe makes it fail.
            let value = f.value.as_str().unwrap_or_default();
            (pods > 1 && s.record.spelling("fails-as", value, "group").is_none()).then(|| {
                let says = s.record.limit("group-restarts-together").and_then(|l| l.says.clone());
                match says {
                    Some(says) => format!("{says}, and {} spells no `fails-as: {value}`", s.record.file),
                    None => format!("{} says nothing of how a multi-node group fails", s.record.file),
                }
            })
        } else if ["engine", "models", "can-run", "runs", "settings", "unit", "runs-on.devices"].iter().any(|k| matches(k, rest))
            || (rest == "precision" && f.value.as_str() == Some("checkpoint"))
        {
            None
        } else if matches("runs-on.sharing", rest) {
            Some("a pod asks for whole devices".to_string())
        } else {
            Some(format!("an LLMInferenceService starts engine '{engine}' with its launch and settings only, and nothing there writes it"))
        };
        match why {
            None => {
                said.written.insert(f.path.clone());
            }
            Some(why) => {
                said.why_not.insert(f.path.clone(), why);
            }
        }
    }
    for wk in &pool.runs {
        let work = format!("work.{wk}");
        for f in rd.fields.iter().filter(|f| matches(&work, &f.path)) {
            match a.work_unwritten(&f.path[work.len() + 1..]) {
                Some(why) => {
                    said.why_not.insert(f.path.clone(), why.to_string());
                }
                None => {
                    said.written.insert(f.path.clone());
                }
            }
        }
    }
}

/// KServe makes a multi-node group as large as one parallel axis says (the
/// record's `sizes-group` axes); a unit of another size is refused.
fn group_size(s: &Slice, w: &mut Writer, pool: &PoolNode, pods: u64) {
    let sizing: Vec<(&String, i64)> = pool
        .unit
        .parallel
        .iter()
        .filter(|(axis, n)| **n > 1 && s.record.spelling("axes", axis, "sizes-group") == Some("yes"))
        .map(|(axis, n)| (axis, *n))
        .collect();
    let fits = matches!(sizing.as_slice(), [(_, n)] if u64::try_from(*n).ok() == Some(pods));
    if fits {
        return;
    }
    let says = s.record.limit("group-size").and_then(|l| l.says.clone()).unwrap_or_default();
    let layout: Vec<String> = pool.unit.parallel.iter().map(|(a, n)| format!("{a} {n}")).collect();
    w.refuse(
        Refusal::new(
            CANNOT_CARRY,
            format!("pool '{}' spans {pods} machines with {}, and in KServe {says}", pool.name, layout.join(", ")),
            format!("exactly one group-sizing axis of {pods}"),
            format!(
                "the axes that size a group are {}",
                s.record
                    .spellings
                    .get("axes")
                    .map(|m| m
                        .iter()
                        .filter(|(_, k)| k.get("sizes-group").map(String::as_str) == Some("yes"))
                        .map(|(a, _)| format!("'{a}'"))
                        .collect::<Vec<_>>()
                        .join(", "))
                    .unwrap_or_default()
            ),
            format!("Lay pool '{}' out so one such axis spans its machines, or render it on a target that takes a group size as written.", pool.name),
        )
        .on(format!("pools.{}.unit", pool.name)),
    );
}

/// The pod spec of one role of a unit: the substrate's pod template, its
/// slots re-placed at a PodSpec's root by the record, its labels left to the
/// workload's own, its container named as KServe's presets name theirs, and
/// a worker's left unprobed when the unit serves from its leader.
fn pod(s: &Slice, w: &mut Writer, unit: &Unit, a: &Assembled, role: Role) -> Draft {
    // A worker of a unit that serves from its leader answers no probe:
    // probed, it would never be ready.
    let mut unprobed = unit.pool.clone();
    if role == Role::Worker && unprobed.engine.launch.as_ref().is_none_or(|l| l.serves_from == "leader") {
        unprobed.engine.probes.clear();
    }
    let mut d = kube::pod_template(w, &PodTemplate { rd: s.resolved, pool: &unprobed, launch: a, role, class: unit.class.as_deref(), labels: &[] });
    if let Some(name) = s.record.spelling("containers", CONTAINER, "name") {
        w.set(&mut d, "container-name", &["0"], json!(name));
    }
    // KServe layers its preset under this pod spec, keyed by the container's
    // name: the preset's own command (which starts its engine, the launch's
    // arguments appended to it) stays unless this one names the engine's
    // program, and so does its startup probe unless this one writes the
    // engine's own.
    let says = s.record.limit("preset-command").and_then(|l| l.says.clone()).unwrap_or_default();
    if unit.pool.engine.image.as_ref().is_none_or(|i| i.command.is_empty()) {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!(
                    "engine '{}' of pool '{}' names no program its build starts, and in KServe {says}",
                    unit.pool.engine.name, unit.pool.name
                ),
                "the program the engine's build starts, `image.command`, to write as the container's command".to_string(),
                format!("engines/{}.yaml gives none", unit.pool.engine.name),
                format!("Add `command:` to `image:` in engines/{}.yaml.", unit.pool.engine.name),
            )
            .on(format!("pools.{}.engine", unit.pool.name)),
        );
    }
    let asks_started = unprobed.engine.probes.iter().any(|p| p.name == "started");
    if let Some(p) = unprobed.engine.probes.iter().find(|p| p.name == "ready" && !p.path.is_empty() && !asks_started) {
        w.set(&mut d, "container-startup-path", &["0"], json!(p.path));
        w.set(&mut d, "container-startup-port", &["0"], json!(p.port));
    }
    d
}

/// Every field this render did not write: read when written, carried by a
/// piece the site runs that can carry it, or — when it was this target's to
/// write — left out with why (the harness refuses a `never` one). A field
/// given to another target of the set is left to it.
fn the_rest(s: &Slice, w: &mut Writer, said: &Said) {
    let rows = carriers();
    let target = s.target;
    for f in s.resolved.fields.iter().filter(|f| !f.consumed_by_compiler) {
        if said.refused.iter().any(|r| matches(r, &f.path)) {
            continue;
        }
        if said.written.contains(&f.path) {
            w.read(&f.path);
            continue;
        }
        if let Some(piece) = carrier(s, &rows, f).filter(|_| s.assigned.contains(&f.path) || s.unassigned.contains(&f.path) || said.why_not.contains_key(&f.path)) {
            w.carried(&f.path, piece, &format!("{target} has no field for it; the {} carries it", piece.word()));
            continue;
        }
        if let Some(why) = said.why_not.get(&f.path) {
            w.unrendered(&f.path, why);
        } else if s.assigned.contains(&f.path) {
            w.unrendered(&f.path, &format!("{target} has no field for it, and no piece this site runs carries it"));
        }
    }
}

/// The first piece the site runs that `spec/serving-fit.yaml` lets carry `f`.
fn carrier(s: &Slice, rows: &[CarrierRow], f: &FieldFact) -> Option<Piece> {
    PIECES.into_iter().find(|p| s.profile.contains(p) && piece_carries(rows, *p, f))
}

/// The value at a dotted path, with no places in it.
fn get<'v>(v: &'v Value, dotted: &str) -> Option<&'v Value> {
    dotted.split('.').filter(|k| !k.is_empty()).try_fold(v, |here, k| here.get(k))
}

fn lacks(record: &TargetRecord, what: &str, add: &str) -> Refusal {
    Refusal::new(
        CANNOT_CARRY,
        format!("{} lists no {what}", record.file),
        format!("{what}, with where it was read"),
        String::new(),
        format!("Add {add} to {}.", record.file),
    )
    .at(record.file.clone())
}
