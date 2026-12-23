//! **LeaderWorkerSet** (docs/102 §9.3, plan §8.4): one object per pool and
//! device-class group, the pool's unit written as one group of pods.
//!
//! | Deployment | LeaderWorkerSet |
//! |---|---|
//! | a pool's unit, `pods` | one group, `size` = pods |
//! | `launch.leader` / `launch.workers` | the leader and the worker template (one template when the unit is one pod) |
//! | `fails-as` | the group's restart policy, as the record spells it (`unit` → recreate the whole group) |
//! | `replicas.pools.<p>.at-least` (or the group's share of it) | `replicas`; the rest is the controller's |
//! | dynamic launch variables | as LWS gives them to a group's pods (`supplies:`); static ones as literals |
//!
//! What a LeaderWorkerSet does not hold — the route, admission, hand-offs,
//! the bounds a controller keeps, changes, promises — is carried by a piece of
//! `pact` the site runs that can carry it, or left to the harness, which
//! refuses a `never` field nobody carries. A unit of several members is
//! refused: a group has one worker template. LWS has no controller of its own
//! that writes what `pact` writes, so the record lists no co-writer.

use pact_loader::serving::resolved::{FieldFact, PoolNode};
use serde_json::{Value, json};

use super::pods::{Said, class_groups, get, lacks, pool_fields, the_rest, updates};
use crate::contract::*;
use crate::harness::matches;
use crate::kube::{self, PodTemplate, Role};
use crate::launch;
use crate::names::{self, REVISION, UNIT};
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::Writer;

/// The LeaderWorkerSet renderer.
pub struct Lws;

/// The record's object kind every group set is written as.
const OBJECT: &str = "leader-worker-set";

/// Every slot of its own record this renderer writes through.
const SLOTS: [&str; 9] = ["update-extra", "update-missing", "replicas", "group-size", "leader-template", "worker-template", "restart-policy", "pod-label", "available"];


impl Renderer for Lws {
    fn id(&self) -> &'static str {
        "lws"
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
        if !record.objects.contains_key(OBJECT) {
            missing.push(lacks(record, &format!("object '{OBJECT}'"), &format!("`objects.{OBJECT}`")));
        }
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Description {
            slots: SLOTS.iter().map(|s| s.to_string()).collect(),
            objects: vec![OBJECT.to_string()],
            modes: self.modes().to_vec(),
            co_writers: Vec::new(),
        })
    }

    fn render(&self, s: &Slice, lock: &Lock, _mode: Mode, w: &mut Writer) {
        let rd = s.resolved;
        let mut said = Said::default();
        for pool in rd.pools.iter().filter(|p| s.starts(p)) {
            group_sets(s, lock, w, pool, &mut said);
        }
        // A kept entry is never stale when nothing but the engine's own cache
        // holds it: no tier beyond the device is written here.
        for f in rd.fields.iter().filter(|f| f.path.starts_with("keeps.") && f.path.ends_with(".stale-at-most")) {
            if f.value.as_str() == Some("none") {
                said.written.insert(f.path.clone());
            }
        }
        w.wrote(kube::writes(s));
        the_rest(s, w, &said);
    }

    /// Each template of each group set read back as a unit: its unit label,
    /// pool (`pact/pool`), revision, the fence generation it was rendered
    /// under (`pact/generation`), whether the engine agent drained it
    /// (`pact/drained: yes`, never written by a renderer), its role, and the
    /// group count. Ready groups are the set's `status.readyReplicas` (its
    /// JSON name read from lws
    /// api/disaggregatedset/v1/disaggregatedset_types.go:445, the set that
    /// embeds an LWS; a controller that builds LWS objects for another
    /// target reads the same status field, cited in the phase 3-4 notes).
    /// LWS keeps no restart count (its status holds conditions and counts,
    /// lws api/leaderworkerset/v1/zz_generated.deepcopy.go:240-249), so
    /// restarts are left unknown.
    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice {
        let mut o = ObservedSlice::default();
        let Some(kind) = record.objects.get(OBJECT).map(|k| k.kind.clone()) else {
            return o;
        };
        let full = |slot: &str| record.slot(slot).ok().map(|p| p.full());
        let labels_at = record.slot("pod-label").ok().and_then(|p| p.within);
        for ob in objects.iter().filter(|ob| ob.kind == kind) {
            let Body::Manifest(v) = &ob.body else {
                continue;
            };
            let replicas = full("replicas").and_then(|p| get(v, &p)).and_then(Value::as_i64);
            let ready = get(v, "status.readyReplicas").and_then(Value::as_i64);
            for (slot, role) in [("leader-template", "leader"), ("worker-template", "worker")] {
                let Some(template) = full(slot).and_then(|p| get(v, &p)) else {
                    continue;
                };
                let labels = labels_at.as_deref().and_then(|p| get(template, p));
                let label = |k: &str| labels.and_then(|l| l.get(k)).and_then(Value::as_str).map(str::to_string);
                o.units.push(ObservedUnit {
                    unit: label(UNIT).unwrap_or_default(),
                    revision: names::stamped(v, labels, REVISION),
                    role: Some(role.to_string()),
                    mode: Some(Mode::Native.word().to_string()),
                    drained: label(names::DRAINED).as_deref() == Some("yes"),
                    replicas,
                    pool: label(names::POOL),
                    generation: names::stamped(v, labels, names::GENERATION).and_then(|g| g.parse().ok()),
                    ready,
                    restarts: None,
                    started_at: None,
                    rotations: None,
                });
            }
        }
        o.units.sort_by(|a, b| (&a.unit, &a.role).cmp(&(&b.unit, &b.role)));
        o
    }
}

/// The group sets of one pool: one per device-class group it is assigned.
fn group_sets(s: &Slice, lock: &Lock, w: &mut Writer, pool: &PoolNode, said: &mut Said) {
    let rd = s.resolved;
    let p = &pool.name;
    let prefix = format!("pools.{p}");
    let fields: Vec<&FieldFact> = rd.fields.iter().filter(|f| matches(&prefix, &f.path)).collect();

    // One worker template: a unit of members that differ is refused.
    let members_written = fields.iter().any(|f| matches(&format!("{prefix}.unit.members"), &f.path) && f.origin != "absent-means");
    if pool.unit.members.len() > 1 || members_written {
        let names: Vec<String> = pool.unit.members.iter().map(|m| format!("'{}'", m.name)).collect();
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!(
                    "pool '{p}' is a unit of members{} that run different pods, and a LeaderWorkerSet has one worker template",
                    if names.is_empty() { String::new() } else { format!(" ({})", names.join(", ")) }
                ),
                "a target that starts each member of one unit from its own pod template".to_string(),
                format!("{} has one leader template and one worker template per group", w.record().file),
                format!("Render pool '{p}' on a target whose units hold several members, or make its unit one member."),
            )
            .on(prefix.clone()),
        );
        said.refused.push(prefix);
        return;
    }

    let a = launch::assemble(rd, pool, s.record, s.substrate);
    for r in &a.refusals {
        w.refuse(r.clone());
    }
    let restart = pool.unit.fails_as.as_deref().map(|v| (v, s.record.spelling("fails-as", v, "restart-policy")));
    pool_fields(s, w, pool, &a, "a LeaderWorkerSet", said);
    // One group set per device-class group.
    let groups = class_groups(pool);
    let several = groups.len() > 1;
    // A label asked for the serving pods only goes on the leader's template
    // alone when the workers answer no calls.
    let labels = names::pod_labels_of(rd, p, &s.wanted_pod_labels, true);
    let worker_labels = names::pod_labels_of(rd, p, &s.wanted_pod_labels, names::every_pod_serves(pool));
    let pods = pool.unit.pods.max(1);
    for (class, replicas) in &groups {
        let suffix = if several { class.as_deref() } else { None };
        let name = names::object_name(s.record, &rd.deployment, Some(p), suffix);
        let mut d = w.draft(OBJECT, &name);
        if s.counted_outside() {
            w.left_counts_out();
        } else if let Some(n) = replicas {
            w.set(&mut d, "replicas", &[], json!(n));
            for f in rd.fields.iter().filter(|f| f.path == format!("replicas.pools.{p}.at-least")) {
                said.written.insert(f.path.clone());
            }
        }
        updates(w, &mut d, pool, said);
        w.set(&mut d, "group-size", &[], json!(pods));
        // A worker of a unit that serves from its leader answers no probe:
        // probed, it would never be ready, and the group never available.
        let unprobed = unprobed_worker(pool);
        let template = |role: Role, w: &mut Writer| {
            let mut pod = kube::pod_template(
                w,
                &PodTemplate {
                    rd,
                    pool: if role == Role::Worker { &unprobed } else { pool },
                    launch: &a,
                    role,
                    class: class.as_deref(),
                    labels: if role == Role::Worker { &worker_labels } else { &labels },
                },
            );
            kube::seal(w, &mut pod, rd, lock, Some(pool));
            pod
        };
        if pods > 1 {
            let leader = template(Role::Leader, w);
            w.put(&mut d, "leader-template", &[], leader);
            let worker = template(Role::Worker, w);
            w.put(&mut d, "worker-template", &[], worker);
        } else {
            // A group of one pod: the leader is the only pod, started from the
            // worker template, which LWS uses when no leader template is given.
            let only = template(Role::Leader, w);
            w.put(&mut d, "worker-template", &[], only);
        }
        if let Some((_, Some(policy))) = restart {
            w.set(&mut d, "restart-policy", &[], json!(policy));
        }
        let id = w.finish(d, OBJECT, &name, &format!("{name}.yaml"));
        w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        w.verify(&id, "available", &[], "True");
    }
}

/// The pool a worker's pod is built from: without the engine's probes when
/// the unit serves from its leader (`launch.serves-from`), since a worker
/// then answers none.
fn unprobed_worker(pool: &PoolNode) -> PoolNode {
    let mut p = pool.clone();
    if p.engine.launch.as_ref().is_none_or(|l| l.serves_from == "leader") {
        p.engine.probes.clear();
    }
    p
}
