//! **Kubernetes itself**: a cluster with no serving operator on it, one
//! Deployment per pool and device-class group, and one Service per pool that
//! answers calls.
//!
//! | Deployment | Kubernetes |
//! |---|---|
//! | a pool's unit of one pod | a Deployment's pod template |
//! | `replicas.pools.<p>.at-least` (or the group's share of it) | `replicas`, left out when counted outside `pact`; the rest is the controller's |
//! | a pool whose port `serves: [api]` | a Service over its pods of this revision's pool, on that port |
//!
//! A Deployment starts pods that know nothing of each other, so a unit of
//! several pods is refused. Route, hand-offs, bounds and
//! promises are carried by a piece of `pact` the site runs, or left to the
//! harness; `targets/pods.rs` holds that reading of a pool.
//!
//! The Service chooses pods by the deployment and pool labels alone, not by
//! the revision, so both revisions of a rolling change answer behind it.

use serde_json::{Value, json};

use super::pods::{Said, class_groups, get, lacks, pool_fields, the_rest, updates};
use crate::contract::*;
use crate::kube::{self, PodTemplate, Role};
use crate::launch;
use crate::names::{self, DEPLOYMENT, POOL, REVISION, UNIT};
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::Writer;

/// The Kubernetes renderer.
pub struct Kubernetes;

const WORKLOAD: &str = "deployment";
const SERVICE: &str = "service";

/// Every slot of its own record this renderer writes through.
const SLOTS: [&str; 10] = ["update-extra", "update-missing", "replicas", "selector-label", "template", "service-label", "service-port-name", "service-port", "service-target-port", "available"];

impl Renderer for Kubernetes {
    fn id(&self) -> &'static str {
        "kubernetes"
    }

    fn version(&self) -> u32 {
        1
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        let slots = SLOTS.iter().filter(|s| !record.slots.contains_key(**s)).map(|s| lacks(record, &format!("slot '{s}'"), &format!("`slots.{s}`")));
        let objects = [WORKLOAD, SERVICE].into_iter().filter(|o| !record.objects.contains_key(*o)).map(|o| lacks(record, &format!("object '{o}'"), &format!("`objects.{o}`")));
        let missing: Vec<Refusal> = slots.chain(objects).collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Description {
            slots: SLOTS.iter().map(|s| s.to_string()).collect(),
            objects: vec![WORKLOAD.to_string(), SERVICE.to_string()],
            modes: self.modes().to_vec(),
            co_writers: Vec::new(),
        })
    }

    fn render(&self, s: &Slice, lock: &Lock, _mode: Mode, w: &mut Writer) {
        let rd = s.resolved;
        let mut said = Said::default();
        for pool in rd.pools.iter().filter(|p| s.starts(p)) {
            let p = &pool.name;
            let pods: u64 = if pool.unit.members.is_empty() { pool.unit.pods.max(1) } else { pool.unit.members.iter().map(|m| m.pods.max(1)).sum() };
            if pods > 1 {
                w.refuse(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!("each member of pool '{p}' is {pods} pods started together, and a Deployment starts pods that know nothing of each other"),
                        "a unit of one pod".to_string(),
                        format!("{} has one template of one pod", w.record().file),
                        format!("Render pool '{p}' on a target that starts a group of pods as one, or lay its unit out on one machine."),
                    )
                    .on(format!("pools.{p}.unit")),
                );
                said.refused.push(format!("pools.{p}"));
                continue;
            }
            let a = launch::assemble(rd, pool, s.record, s.substrate);
            for r in &a.refusals {
                w.refuse(r.clone());
            }
            pool_fields(s, w, pool, &a, "a Deployment", &mut said);
            let labels = names::pod_labels(rd, p, &s.wanted_pod_labels);
            let chosen: Vec<(String, String)> = labels.iter().filter(|(k, _)| k == DEPLOYMENT || k == POOL).cloned().collect();
            let groups = class_groups(pool);
            let several = groups.len() > 1;
            for (class, replicas) in &groups {
                let name = names::object_name(s.record, &rd.deployment, Some(p), if several { class.as_deref() } else { None });
                let mut d = w.draft(WORKLOAD, &name);
                if s.counted_outside() {
                    w.left_counts_out();
                } else if let Some(n) = replicas {
                    w.set(&mut d, "replicas", &[], json!(n));
                    said.written.insert(format!("replicas.pools.{p}.at-least"));
                }
                for (k, v) in &chosen {
                    w.set(&mut d, "selector-label", &[k], json!(v));
                }
                updates(w, &mut d, pool, &mut said);
                // Two Deployments of one pool each count their own pods: a
                // pod is told apart by its class.
                let mut own = labels.clone();
                if several && let Some(class) = class {
                    let value = json!(names::dns(class, class, 63));
                    w.set(&mut d, "selector-label", &[CLASS], value.clone());
                    own.push((CLASS.to_string(), value.as_str().unwrap_or_default().to_string()));
                    own.sort();
                }
                let mut pod = kube::pod_template(w, &PodTemplate { rd, pool, launch: &a, role: Role::Leader, class: class.as_deref(), labels: &own });
                kube::seal(w, &mut pod, rd, lock, Some(pool));
                w.put(&mut d, "template", &[], pod);
                let id = w.finish(d, WORKLOAD, &name, &format!("{name}.yaml"));
                w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
                w.verify(&id, "available", &[], "True");
            }
            if let Some(port) = pool.engine.ports.iter().find(|x| x.serves.iter().any(|v| v == "api")) {
                let name = names::object_name(s.record, &rd.deployment, Some(p), None);
                let mut d = w.draft(SERVICE, &name);
                for (k, v) in &chosen {
                    w.set(&mut d, "service-label", &[k], json!(v));
                }
                w.set(&mut d, "service-port-name", &["0"], json!(port.name));
                w.set(&mut d, "service-port", &["0"], json!(port.number));
                w.set(&mut d, "service-target-port", &["0"], json!(port.name));
                let id = w.finish(d, SERVICE, &name, &format!("{name}-service.yaml"));
                w.op(&id, Phase::Build, Vec::new());
            }
        }
        for f in rd.fields.iter().filter(|f| f.path.starts_with("keeps.") && f.path.ends_with(".stale-at-most")) {
            if f.value.as_str() == Some("none") {
                said.written.insert(f.path.clone());
            }
        }
        w.wrote(kube::writes(s));
        the_rest(s, w, &said);
    }

    /// Each Deployment read back as one pool's units: how many it asks for
    /// and how many are ready (`status.readyReplicas`), by the labels of its
    /// template.
    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice {
        let mut o = ObservedSlice::default();
        let Some(kind) = record.objects.get(WORKLOAD).map(|k| k.kind.clone()) else {
            return o;
        };
        let full = |slot: &str| record.slot(slot).ok().map(|p| p.full());
        for ob in objects.iter().filter(|ob| ob.kind == kind) {
            let Body::Manifest(v) = &ob.body else {
                continue;
            };
            let Some(labels) = full("template").and_then(|p| get(v, &p)).and_then(|t| get(t, "metadata.labels")) else {
                continue;
            };
            let label = |k: &str| labels.get(k).and_then(Value::as_str).map(str::to_string);
            o.units.push(ObservedUnit {
                unit: label(UNIT).unwrap_or_default(),
                revision: names::stamped(v, Some(labels), REVISION),
                role: None,
                mode: Some(Mode::Native.word().to_string()),
                drained: label(names::DRAINED).as_deref() == Some("yes"),
                replicas: full("replicas").and_then(|p| get(v, &p)).and_then(Value::as_i64),
                pool: label(names::POOL),
                generation: names::stamped(v, Some(labels), names::GENERATION).and_then(|g| g.parse().ok()),
                ready: get(v, "status.readyReplicas").and_then(Value::as_i64),
                restarts: None,
                started_at: None,
                rotations: None,
            });
        }
        o.units.sort_by(|a, b| (&a.unit, &a.pool).cmp(&(&b.unit, &b.pool)));
        o
    }
}

/// The label that tells a pool's Deployments apart when it runs on several
/// device classes.
const CLASS: &str = "pact/class";
