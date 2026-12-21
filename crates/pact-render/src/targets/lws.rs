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

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{FieldFact, PoolNode};
use serde_json::{Value, json};

use crate::contract::*;
use crate::harness::{CarrierRow, carriers, matches, piece_carries};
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
const SLOTS: [&str; 7] = ["replicas", "group-size", "leader-template", "worker-template", "restart-policy", "pod-label", "available"];

/// The pieces of `pact` tried, in order, for a field the objects do not hold.
const PIECES: [Piece; 5] = [Piece::Walker, Piece::Gateway, Piece::EngineAgent, Piece::Controller, Piece::Observer];

impl Renderer for Lws {
    fn id(&self) -> &'static str {
        "lws"
    }

    fn version(&self) -> u32 {
        1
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
                    revision: label(REVISION),
                    role: Some(role.to_string()),
                    mode: Some(Mode::Native.word().to_string()),
                    drained: label(names::DRAINED).as_deref() == Some("yes"),
                    replicas,
                    pool: label(names::POOL),
                    generation: label(names::GENERATION).and_then(|g| g.parse().ok()),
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

/// What this render has decided about the fields: written into its objects,
/// or already refused (so nothing else is said of them), with why a field of
/// a pool it rendered was not written.
#[derive(Default)]
struct Said {
    written: BTreeSet<String>,
    refused: Vec<String>,
    why_not: BTreeMap<String, String>,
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
    let engine = &pool.engine.name;

    // Which of the pool's fields the objects hold.
    let unspelled: BTreeSet<&str> = a.unspelled.iter().map(String::as_str).collect();
    let in_files: BTreeSet<&str> =
        pool.engine.settings.iter().filter(|x| x.name.is_some() && x.into.as_deref() == Some("file")).map(|x| x.neutral.as_str()).collect();
    let restart = pool.unit.fails_as.as_deref().map(|v| (v, s.record.spelling("fails-as", v, "restart-policy")));
    for f in &fields {
        let rest = &f.path[prefix.len() + 1..];
        let why = if let Some(why) = a.unwritten(rest) {
            Some(why.to_string())
        } else if let Some(neutral) = rest.strip_prefix("settings.") {
            if unspelled.contains(neutral) {
                Some(format!("engine '{engine}' spells no name for setting '{neutral}'"))
            } else if in_files.contains(neutral) {
                Some(format!("setting '{neutral}' is written into a file, and a LeaderWorkerSet writes no files"))
            } else {
                None
            }
        } else if rest == "unit.fails-as" {
            match restart {
                Some((v, None)) => Some(format!("{} spells no restart policy for `fails-as: {v}`", w.record().file)),
                _ => None,
            }
        } else if ["engine", "models", "can-run", "runs", "settings", "unit", "runs-on.devices"].iter().any(|k| matches(k, rest))
            || (rest == "precision" && f.value.as_str() == Some("checkpoint"))
        {
            None
        } else if matches("runs-on.keep-together", rest) {
            Some("the LeaderWorkerSet's placement fields are not in the sources it was read from".to_string())
        } else if matches("runs-on.sharing", rest) {
            Some("a pod asks for whole devices".to_string())
        } else {
            Some(format!("a LeaderWorkerSet starts engine '{engine}' with its launch and settings only, and nothing there writes it"))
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

    // One group set per device-class group.
    let groups: Vec<(Option<String>, Option<i64>)> = if pool.assignment.is_empty() {
        vec![(pool.engine.key.device_class.clone(), pool.replicas.as_ref().and_then(|r| r.at_least))]
    } else {
        pool.assignment
            .iter()
            .map(|g| (Some(g.class.clone()), g.members_at_least.or_else(|| pool.replicas.as_ref().and_then(|r| r.at_least))))
            .collect()
    };
    let several = groups.len() > 1;
    // A label asked for the serving pods only goes on the leader's template
    // alone when the workers answer no calls.
    let labels = names::pod_labels_of(rd, lock, p, &s.wanted_pod_labels, true);
    let worker_labels = names::pod_labels_of(rd, lock, p, &s.wanted_pod_labels, names::every_pod_serves(pool));
    let pods = pool.unit.pods.max(1);
    for (class, replicas) in &groups {
        let suffix = if several { class.as_deref() } else { None };
        let name = names::object_name(s.record, &rd.deployment, Some(p), suffix);
        let mut d = w.draft(OBJECT, &name);
        if let Some(n) = replicas {
            w.set(&mut d, "replicas", &[], json!(n));
            for f in rd.fields.iter().filter(|f| f.path == format!("replicas.pools.{p}.at-least")) {
                said.written.insert(f.path.clone());
            }
        }
        w.set(&mut d, "group-size", &[], json!(pods));
        // A worker of a unit that serves from its leader answers no probe:
        // probed, it would never be ready, and the group never available.
        let unprobed = unprobed_worker(pool);
        let template = |role: Role, w: &mut Writer| {
            kube::pod_template(
                w,
                &PodTemplate {
                    rd,
                    pool: if role == Role::Worker { &unprobed } else { pool },
                    launch: &a,
                    role,
                    class: class.as_deref(),
                    labels: if role == Role::Worker { &worker_labels } else { &labels },
                },
            )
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
