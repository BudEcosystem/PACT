//! **AIBrix** (docs/102 §9.2): a deployment as one StormService.
//!
//! | The deployment | The StormService |
//! |---|---|
//! | the deployment | one object, named for it |
//! | a pool (per member of a unit, per device class it is split over) | one role; its pod template from [`crate::kube`] |
//! | `unit.pods` | the role's `podGroupSize` |
//! | every count tied to every other by a pinned ratio | `Replica` mode: role counts in the ratio, whole RoleSets scaled |
//! | any other shape | `Pooled` mode: one RoleSet, each role starting at its pool's `at-least`; the controller carries the rest |
//! | a work kind the record spells | the role's label the gateway pairs roles by |
//! | a step from one spelled kind to the kind it `hands-to` | the gateway's own pair routing (read) |
//! | any other step between pools | refused in `native`; carried by the walker in front, in `staged` |
//! | a pool only the walker sends requests to | a role with no label the gateway finds pods by |
//! | a change that drains within a time | the role's drain timeout |
//!
//! What AIBrix cannot hold is carried by a thin piece of `pact` the site runs
//! (admission and the picker's fallback by the gateway piece, counts by the
//! controller, other hand-offs by the walker, changes by the engine agent) or
//! refused. Every place written is a slot of the record
//! (`records/render-targets/aibrix.yaml`) or of its substrate; every vendor
//! word — kinds, modes, label keys, strategies — is in the record. Nothing
//! here branches on an engine.
//!
//! The record's `strategy-header` co-writer has no slot (no surviving file
//! places the switch), so it is never turned off: a render that read what it
//! touches would be refused by the harness. `observe()` reports it enabled.
//!
//! No surviving file shows a StormService status field, so the `verify` op
//! carries no condition.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{AssignmentGroup, FieldFact, MemberNode, PoolNode, ResolvedDeployment};
use serde_json::{Value, json};

use crate::contract::*;
use crate::harness::matches;
use crate::kube::{self, PodTemplate};
use crate::launch::{self, Assembled};
use crate::names;
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::Writer;

mod observe;

/// The renderer.
pub struct Aibrix;

/// The record's `renderer:`.
pub const ID: &str = "aibrix";
/// The object every render writes.
pub const OBJECT: &str = "storm-service";
/// The co-writer that would scale roles beside the controller.
pub const AUTOSCALER: &str = "pod-autoscaler";
/// The co-writer a request header is.
pub const STRATEGY_HEADER: &str = "strategy-header";

/// Every slot of the record this renderer writes.
pub const SLOTS: [&str; 14] = [
    "engine-label",
    "mode",
    "replicas",
    "update-strategy",
    "roles",
    "role-name",
    "role-replicas",
    "role-pod-group-size",
    "role-drain-timeout",
    "role-template",
    "role-label",
    "model-label",
    "port-label",
    "metric-port-label",
];

/// The bind times a setting may be written at by the engine agent.
const LIVE: [&str; 3] = ["live", "request", "step"];

impl Renderer for Aibrix {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        1
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native, Mode::Staged]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        let mut missing = Vec::new();
        let lacks = |what: String, add: String| {
            Refusal::new(CANNOT_CARRY, format!("{} lists no {what}", record.file), format!("{what}, with where it was read"), String::new(), add).at(record.file.clone())
        };
        for s in SLOTS {
            if !record.slots.contains_key(s) {
                missing.push(lacks(format!("slot '{s}'"), format!("Add `{s}:` under `slots:` in {}.", record.file)));
            }
        }
        if !record.objects.contains_key(OBJECT) {
            missing.push(lacks(format!("object '{OBJECT}'"), format!("Add `{OBJECT}:` under `objects:` in {}.", record.file)));
        }
        for m in self.modes() {
            if record.mode(*m).is_none() {
                missing.push(lacks(format!("mode '{}'", m.word()), format!("Add `{}:` under `modes:` in {}.", m.word(), record.file)));
            }
        }
        if record.co_writer(AUTOSCALER).is_none() {
            missing.push(lacks(format!("co-writer '{AUTOSCALER}'"), format!("Add `{AUTOSCALER}:` under `co-writers:` in {}.", record.file)));
        }
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Description {
            slots: SLOTS.iter().map(|s| (*s).to_string()).collect(),
            objects: vec![OBJECT.to_string()],
            modes: self.modes().to_vec(),
            co_writers: record.co_writers.iter().map(|c| c.name.clone()).collect(),
        })
    }

    fn render(&self, slice: &Slice, lock: &Lock, mode: Mode, w: &mut Writer) {
        Render::new(slice, lock, mode).run(w);
    }

    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice {
        observe::observe(objects, record)
    }
}

/// One role of the StormService.
struct RolePlan<'a> {
    pool: &'a PoolNode,
    member: Option<&'a MemberNode>,
    group: Option<&'a AssignmentGroup>,
    /// The gateway's label for it, when every work it runs is one spelled kind.
    label: Option<String>,
    name: String,
    /// Pods per member: the role's `podGroupSize`.
    pods: u64,
    replicas: i64,
}

/// How the counts scale.
struct Shape {
    /// Every count tied to every other by a pinned ratio.
    pinned: bool,
    /// Per pool, how many members one RoleSet holds (`pinned` only).
    counts: BTreeMap<String, i64>,
    /// `spec.replicas`.
    sets: i64,
}

struct Render<'s, 'a> {
    s: &'s Slice<'a>,
    rd: &'a ResolvedDeployment,
    record: &'a TargetRecord,
    lock: &'s Lock,
    mode: Mode,
    /// The pools this target was given, sorted by id.
    pools: Vec<&'a PoolNode>,
}

impl<'s, 'a> Render<'s, 'a> {
    fn new(s: &'s Slice<'a>, lock: &'s Lock, mode: Mode) -> Self {
        let rd = s.resolved;
        let pools = rd
            .pools
            .iter()
            .filter(|p| !p.outside && s.assigned.contains(&format!("pools.{}.engine", p.name)))
            .collect();
        Render {
            s,
            rd,
            record: s.record,
            lock,
            mode,
            pools,
        }
    }

    fn rendered(&self, pool: &str) -> bool {
        self.pools.iter().any(|p| p.name == pool)
    }

    fn spelled(&self, what: &str, name: &str, key: &str) -> Option<String> {
        self.record.spelling(what, name, key).map(str::to_string)
    }

    /// Spelling `spellings.<what>.<name>.<key>`, or a refusal naming it.
    fn needed(&self, w: &mut Writer, what: &str, name: &str, key: &str) -> Option<String> {
        let found = self.spelled(what, name, key);
        if found.is_none() {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{} spells no `{key}` for '{name}' under `spellings.{what}`", self.record.file),
                    format!("how {} writes '{name}'", self.s.target),
                    String::new(),
                    format!("Add `{name}: {{{key}: …}}` under `spellings.{what}` in {}.", self.record.file),
                )
                .at(self.record.file.clone()),
            );
        }
        found
    }

    // ------------------------------------------------------------------
    // Fields: read, carried, left out, or refused.

    /// Mark every field assigned to this target that `pattern` names as
    /// read, each by its own path (a path also names what is below it, so a
    /// field with fields below it is left to them).
    fn read(&self, w: &mut Writer, pattern: &str) {
        let assigned = &self.s.assigned;
        for f in assigned.iter().filter(|f| matches(pattern, f)) {
            let inner = assigned.iter().any(|g| g.len() > f.len() && g.starts_with(f.as_str()) && g.as_bytes()[f.len()] == b'.');
            if !inner {
                w.read(f);
            }
        }
    }

    fn mine(&self, path: &str) -> bool {
        self.s.assigned.contains(path)
    }

    fn fields(&self, pattern: &str) -> Vec<&'a FieldFact> {
        self.rd
            .fields
            .iter()
            .filter(|f| !f.consumed_by_compiler && matches(pattern, &f.path))
            .collect()
    }

    /// Carry the fields `pattern` names by `piece`. A best-effort field a
    /// piece the site does not run would carry is left to the harness; a
    /// never field is carried anyway, so the harness refuses it by name.
    fn carry(&self, w: &mut Writer, pattern: &str, piece: Piece, why: &str) {
        let fields = self.fields(pattern);
        if fields.is_empty() {
            return;
        }
        if !self.s.profile.contains(&piece) && !fields.iter().any(|f| f.is_never()) {
            return;
        }
        w.carried(pattern, piece, why);
    }

    fn value(&self, path: &str) -> Option<&'a Value> {
        self.rd.field(path).map(|f| &f.value)
    }

    fn text(&self, path: &str) -> Option<String> {
        self.value(path).and_then(Value::as_str).map(str::to_string)
    }

    // ------------------------------------------------------------------
    // Roles.

    fn kind_of(&self, work: &str) -> Option<String> {
        self.rd.work(work).and_then(|w| w.kind.clone())
    }

    /// The gateway's label for a role running `works`: the spelling of their
    /// one kind, if they have one kind and it is spelled.
    fn label_of(&self, works: &[String]) -> Option<String> {
        let kinds: BTreeSet<Option<String>> = works.iter().map(|w| self.kind_of(w)).collect();
        match kinds.into_iter().collect::<Vec<_>>().as_slice() {
            [Some(kind)] => self.spelled("work-kinds", kind, "role-name"),
            _ => None,
        }
    }

    fn pool_label(&self, pool: &PoolNode) -> Option<String> {
        let works = if pool.runs.is_empty() { &pool.can_run } else { &pool.runs };
        self.label_of(works)
    }

    fn at_least(pool: &PoolNode) -> i64 {
        pool.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1).max(0)
    }

    fn roles(&self, shape: &Shape) -> Vec<RolePlan<'a>> {
        let mut out: Vec<RolePlan<'a>> = Vec::new();
        for &pool in &self.pools {
            let groups: Vec<Option<&'a AssignmentGroup>> = if pool.assignment.is_empty() { vec![None] } else { pool.assignment.iter().map(Some).collect() };
            let members: Vec<Option<&'a MemberNode>> = if pool.unit.members.is_empty() { vec![None] } else { pool.unit.members.iter().map(Some).collect() };
            for group in &groups {
                for member in &members {
                    let label = match member {
                        Some(m) => self.label_of(&m.runs),
                        None => self.pool_label(pool),
                    };
                    let mut parts = vec![label.clone().unwrap_or_else(|| pool.name.clone())];
                    if let (Some(m), true) = (member, members.len() > 1) {
                        parts.push(m.name.clone());
                    }
                    if let (Some(g), true) = (group, groups.len() > 1) {
                        parts.push(g.class.clone());
                    }
                    let replicas = if shape.pinned {
                        shape.counts.get(&pool.name).copied().unwrap_or(1)
                    } else {
                        group.and_then(|g| g.members_at_least).unwrap_or_else(|| Self::at_least(pool))
                    };
                    out.push(RolePlan {
                        pool,
                        member: *member,
                        group: *group,
                        label,
                        name: parts.join("-"),
                        pods: member.map_or(pool.unit.pods, |m| m.pods).max(1),
                        replicas,
                    });
                }
            }
        }
        // Two pools whose roles would share a name each take their pool's
        // name beside the label.
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for r in &out {
            *seen.entry(r.name.clone()).or_default() += 1;
        }
        for r in &mut out {
            if seen.get(&r.name).copied().unwrap_or(0) > 1 && r.label.is_some() {
                let rest = r.name.strip_prefix(r.label.as_deref().unwrap_or_default()).unwrap_or_default().to_string();
                r.name = format!("{}-{}{rest}", r.label.as_deref().unwrap_or_default(), r.pool.name);
            }
        }
        for r in &mut out {
            let mut id = r.pool.id.clone();
            if let Some(m) = r.member {
                id = m.id.clone();
            }
            if let Some(g) = r.group {
                id.push('/');
                id.push_str(&g.class);
            }
            r.name = names::dns(&r.name, &id, self.record.name_length());
        }
        out
    }

    // ------------------------------------------------------------------
    // Scaling.

    fn ratios(&self) -> Vec<(String, String, Option<f64>, Option<f64>)> {
        self.value("replicas.ratio")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|r| {
                        let t = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                        (t("of"), t("to"), r.get("at-least").and_then(Value::as_f64), r.get("at-most").and_then(Value::as_f64))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn shape(&self) -> Shape {
        let bounded = |sets: i64| Shape {
            pinned: false,
            counts: BTreeMap::new(),
            sets,
        };
        let mixed = self.pools.iter().any(|p| p.assignment.len() > 1);
        let ratios = self.ratios();
        if mixed || self.pools.is_empty() {
            return bounded(1);
        }
        // Per pool, its count in one RoleSet as a fraction (numerator,
        // denominator), from the first pool along the pinned ratios.
        let mut counts: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        counts.insert(self.pools[0].name.clone(), (1, 1));
        let mut tied: Vec<(String, String, (i64, i64))> = Vec::new();
        for (of, to, least, most) in &ratios {
            let (Some(least), Some(most)) = (least, most) else {
                return bounded(1);
            };
            if (least - most).abs() > f64::EPSILON || !self.rendered(of) || !self.rendered(to) {
                return bounded(1);
            }
            let Some(r) = fraction(*least) else {
                return bounded(1);
            };
            tied.push((of.clone(), to.clone(), r));
        }
        loop {
            let mut grew = false;
            for (of, to, (n, d)) in &tied {
                // of / to = n / d.
                match (counts.get(of).copied(), counts.get(to).copied()) {
                    (Some(a), None) => {
                        counts.insert(to.clone(), reduce(a.0 * d, a.1 * n));
                        grew = true;
                    }
                    (None, Some(b)) => {
                        counts.insert(of.clone(), reduce(b.0 * n, b.1 * d));
                        grew = true;
                    }
                    (Some(a), Some(b)) if a.0 * b.1 * d != b.0 * a.1 * n => return bounded(1),
                    _ => {}
                }
            }
            if !grew {
                break;
            }
        }
        if counts.len() != self.pools.len() {
            return bounded(1);
        }
        let lcm_den = counts.values().fold(1i64, |acc, (_, d)| lcm(acc, *d));
        let whole: BTreeMap<String, i64> = counts.iter().map(|(p, (n, d))| (p.clone(), n * (lcm_den / d))).collect();
        let g = whole.values().fold(0i64, |acc, v| gcd(acc, *v)).max(1);
        let whole: BTreeMap<String, i64> = whole.into_iter().map(|(p, v)| (p, (v / g).max(1))).collect();
        let sets = self
            .pools
            .iter()
            .map(|p| {
                let c = whole.get(&p.name).copied().unwrap_or(1);
                (Self::at_least(p) + c - 1) / c
            })
            .max()
            .unwrap_or(1)
            .max(1);
        Shape {
            pinned: true,
            counts: whole,
            sets,
        }
    }

    // ------------------------------------------------------------------
    // Routing.

    /// Whether the gateway itself carries the step `from` → `to`: inside
    /// one pool (the engine's own), or from a role of a spelled kind to a
    /// role of the kind that kind `hands-to`.
    fn routable(&self, from: &str, to: &str) -> bool {
        let pools_of = |work: &str| -> Vec<&'a PoolNode> {
            self.rd
                .work(work)
                .map(|w| w.pools.iter().filter_map(|p| self.pools.iter().copied().find(|q| &q.name == p)).collect())
                .unwrap_or_default()
        };
        let (a, b) = (pools_of(from), pools_of(to));
        if a.is_empty() || b.is_empty() {
            return false;
        }
        if a.iter().all(|p| b.iter().all(|q| p.name == q.name)) {
            return true;
        }
        let (Some(kf), Some(kt)) = (self.kind_of(from), self.kind_of(to)) else {
            return false;
        };
        if self.spelled("work-kinds", &kf, "hands-to").as_deref() != Some(kt.as_str()) {
            return false;
        }
        a.iter().all(|p| self.pool_label(p).is_some()) && b.iter().all(|q| self.pool_label(q).is_some())
    }

    /// The pools a request reaches through the gateway: those running the
    /// work it starts at, and every pool a step the gateway routes leads to
    /// from one of them. Only their pods carry the labels the gateway finds
    /// pods by; a pool the walker alone sends to is not offered to callers.
    fn reached(&self) -> BTreeSet<String> {
        let starts: Vec<String> = match &self.rd.route.starts_at {
            Some(w) => std::iter::once(w.clone()).chain(self.rd.route.also_starts_at.iter().cloned()).collect(),
            None => return self.pools.iter().map(|p| p.name.clone()).collect(),
        };
        let mut works: BTreeSet<String> = starts.into_iter().collect();
        loop {
            let more: Vec<String> = self
                .rd
                .route
                .steps
                .iter()
                .filter(|s| works.contains(&s.from) && !works.contains(&s.to) && self.routable(&s.from, &s.to))
                .map(|s| s.to.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            works.extend(more);
        }
        works
            .iter()
            .filter_map(|w| self.rd.work(w))
            .flat_map(|w| w.pools.iter().cloned())
            .filter(|p| self.rendered(p))
            .collect()
    }

    /// Whether the gateway routes the step between pools `from` and `to`.
    fn pair(&self, from: &str, to: &str) -> bool {
        from != to
            && self.rd.route.steps.iter().any(|s| {
                let on = |w: &str, p: &str| self.rd.work(w).is_some_and(|x| x.pools.iter().any(|q| q == p));
                on(&s.from, from) && on(&s.to, to) && self.routable(&s.from, &s.to)
            })
    }

    // ------------------------------------------------------------------
    // The render.

    fn run(&self, w: &mut Writer) {
        if self.pools.is_empty() {
            return;
        }
        let shape = self.shape();
        let roles = self.roles(&shape);
        let drain = self.drain();
        let scaling = if shape.pinned { "pinned" } else { "bounded" };
        let name = names::object_name(self.record, &self.rd.deployment, None, None);
        let mut d = w.draft(OBJECT, &name);
        if let Some(mode) = self.needed(w, "scaling", scaling, "mode") {
            w.set(&mut d, "mode", &[], json!(mode));
        }
        w.set(&mut d, "replicas", &[], json!(shape.sets));
        if let Some(update) = self.needed(w, "scaling", scaling, "update-strategy") {
            w.set(&mut d, "update-strategy", &[], json!(update));
        }
        let mut unspelled: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut unwritten: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let reached = self.reached();
        for (i, role) in roles.iter().enumerate() {
            let i = i.to_string();
            w.push(&mut d, "roles", &[], json!({}));
            w.set(&mut d, "role-name", &[&i], json!(role.name));
            w.set(&mut d, "role-replicas", &[&i], json!(role.replicas));
            w.set(&mut d, "role-pod-group-size", &[&i], json!(role.pods));
            if let Some(seconds) = drain.as_ref().map(|(s, _)| *s) {
                w.set(&mut d, "role-drain-timeout", &[&i], json!(seconds));
            }
            let (pod, missing, left) = self.pod(w, role, reached.contains(&role.pool.name));
            unspelled.entry(role.pool.name.clone()).or_default().extend(missing);
            unwritten.entry(role.pool.name.clone()).or_default().extend(left);
            w.put(&mut d, "role-template", &[&i], pod);
        }
        let id = w.finish(d, OBJECT, &name, &format!("{name}.yaml"));
        let units: Vec<String> = roles.iter().map(|r| r.pool.unit.id.clone()).collect::<BTreeSet<_>>().into_iter().collect();
        w.op(&id, Phase::Build, units);
        // No surviving file shows a StormService status field to wait on.
        w.op(&id, Phase::Verify, Vec::new());
        w.disabled(AUTOSCALER);

        self.pool_fields(w, &unspelled, &unwritten);
        self.count_fields(w, shape.pinned);
        self.route_fields(w);
        self.state_fields(w, drain.as_ref());
    }

    /// The pod template of one role.
    fn pod(&self, w: &mut Writer, role: &RolePlan, offered: bool) -> (crate::write::Draft, Vec<String>, BTreeMap<String, String>) {
        let mut pool = role.pool.clone();
        if let Some(m) = role.member {
            pool.unit.pods = m.pods.max(1);
            pool.unit.devices_per_pod = m.devices_per_pod;
            pool.unit.parallel = m.parallel.clone();
        }
        let launch: Assembled = launch::assemble(self.rd, &pool, self.record, self.s.substrate);
        for r in &launch.refusals {
            w.refuse(r.clone());
        }
        if pool.unit.pods > 1 && launch.leader != launch.workers {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!(
                        "pool '{}' spans {} machines a member, and engine '{}' starts its first machine and the others with different arguments",
                        pool.name, pool.unit.pods, pool.engine.name
                    ),
                    format!("one launch for every machine of a member, told apart only by the variables {} gives each pod", self.s.target),
                    format!("{} starts every pod of a role's group from the role's one pod template ({})", self.s.target, self.record.file),
                    format!("Write `launch.workers` the same as `launch.leader` in engines/{}.yaml, using `var:` references for what differs, or render this pool on a target with a template for each.", pool.engine.name),
                )
                .on(format!("pools.{}.unit.pods", pool.name)),
            );
        }
        if !launch.files.is_empty() {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("engine '{}' of pool '{}' reads its settings from files ({})", pool.engine.name, pool.name, launch.files.iter().map(|(f, _)| f.as_str()).collect::<Vec<_>>().join(", ")),
                    "a place in the pod template for configuration files".to_string(),
                    format!("{} lists none", self.record.file),
                    "Render this pool on a target that places configuration files.".to_string(),
                )
                .on(format!("pools.{}.settings", pool.name)),
            );
        }
        if !names::every_pod_serves(&pool) && names::wants_serving_only(&pool.name, &self.s.wanted_pod_labels) {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!(
                        "pool '{}' spans {} machines a member and answers calls on the first alone, and a gateway target of this render asks for a label on the pods that answer calls only",
                        pool.name, pool.unit.pods
                    ),
                    "a label on the first pod of a group and not on the others".to_string(),
                    format!("{} starts every pod of a role's group from the role's one template", self.s.target),
                    format!("Render pool '{}' beside the gateway on a target that labels the leader's pod alone.", pool.name),
                )
                .on(format!("pools.{}.unit.pods", pool.name)),
            );
        }
        let labels = names::pod_labels(self.rd, self.lock, &pool.name, &self.s.wanted_pod_labels);
        let mut pod = kube::pod_template(
            w,
            &PodTemplate {
                rd: self.rd,
                pool: &pool,
                launch: &launch,
                role: kube::Role::Leader,
                class: role.group.map(|g| g.class.as_str()),
                labels: &labels,
            },
        );
        let port = |serves: &str| pool.engine.ports.iter().find(|p| p.serves.iter().any(|s| s == serves)).map(|p| p.number.to_string());
        let offer = |v: Option<String>| v.filter(|_| offered);
        let mine: [(&str, &str, Option<String>); 4] = [
            ("role-label", "role", role.label.clone()),
            ("model-label", "model", offer(pool.models.first().cloned())),
            ("port-label", "port", offer(port("api"))),
            ("metric-port-label", "metric-port", offer(port("metrics"))),
        ];
        for (slot, what, value) in mine {
            let Some(value) = value else {
                continue;
            };
            if let Some(key) = self.needed(w, "pod-labels", what, "key") {
                w.set(&mut pod, slot, &[&key], json!(value));
            }
        }
        // The engine, for a pod the gateway reads: with no label it reads
        // every pod as one engine's, so an engine the record does not spell
        // is refused rather than read as that one.
        if offered {
            let engine = &pool.engine.name;
            match self.spelled("engines", engine, "engine-label") {
                Some(value) => {
                    if let Some(key) = self.needed(w, "pod-labels", "engine", "key") {
                        w.set(&mut pod, "engine-label", &[&key], json!(value));
                    }
                }
                None => w.refuse(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!(
                            "the gateway reads the pods of pool '{}' by their engine, and {} spells no engine of its for '{engine}'",
                            pool.name, self.record.file
                        ),
                        format!("`spellings.engines.{engine}.engine-label`: which of the gateway's engines '{engine}' is"),
                        format!("with none, the gateway reads '{engine}' as the engine it takes by default, its metrics and its hand-off protocol"),
                        format!("Spell '{engine}' under `spellings.engines` in {}, or render pool '{}' on another target.", self.record.file, pool.name),
                    )
                    .on(format!("pools.{}.engine", pool.name)),
                ),
            }
            // A pair the gateway routes needs of some engines what no slot
            // here writes.
            let paired = self.pools.iter().any(|q| self.pair(&pool.name, &q.name) || self.pair(&q.name, &pool.name));
            if paired && let Some(needs) = self.spelled("engines", engine, "pd-needs") {
                w.refuse(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!("the gateway pairs pool '{}' with another, and for engine '{engine}' its pairing needs '{needs}' on the pod", pool.name),
                        format!("'{needs}' written on the pod"),
                        format!("{} has no slot for it", self.record.file),
                        "Render this pair staged, so the walker pairs it, or on another target.".to_string(),
                    )
                    .on(format!("pools.{}.engine", pool.name)),
                );
            }
        }
        (pod, launch.unspelled, launch.unwritten)
    }

    fn pool_fields(&self, w: &mut Writer, unspelled: &BTreeMap<String, BTreeSet<String>>, unwritten: &BTreeMap<String, BTreeMap<String, String>>) {
        let none = BTreeMap::new();
        for pool in &self.pools {
            let p = &pool.name;
            let left = unwritten.get(p).unwrap_or(&none);
            // What only a launch writes, and this one does not.
            for (rest, why) in left {
                let path = format!("pools.{p}.{rest}");
                if self.mine(&path) {
                    w.unrendered(&path, why);
                }
            }
            for f in ["engine", "models", "can-run", "runs", "unit.pods", "unit.devices-per-pod", "unit.parallel", "unit.members"] {
                for path in self.s.assigned.iter().filter(|x| matches(&format!("pools.{p}.{f}"), x)) {
                    if !left.contains_key(&path[format!("pools.{p}.").len()..]) {
                        self.read(w, path);
                    }
                }
            }
            // Settings: in the launch when the engine spells them; written
            // while serving by the engine agent when it may; else refused.
            let missing = unspelled.get(p).cloned().unwrap_or_default();
            for f in self.fields(&format!("pools.{p}.settings")).into_iter().filter(|f| self.mine(&f.path)) {
                let neutral = f.path.strip_prefix(&format!("pools.{p}.settings.")).unwrap_or_default();
                if neutral.is_empty() || !missing.contains(neutral) {
                    self.read(w, &f.path);
                } else if LIVE.contains(&f.bound_at.as_str()) {
                    self.carry(w, &f.path, Piece::EngineAgent, "the engine record spells no flag for it, and it may be written while the engine serves");
                } else {
                    w.refuse(
                        Refusal::new(
                            CANNOT_CARRY,
                            format!("setting '{neutral}' of pool '{p}' has no spelling in engine '{}', and it is bound at {}", pool.engine.name, f.bound_at),
                            "the engine's own name for it, so the launch can write it".to_string(),
                            format!("engines/{}.yaml gives it no `name:`", pool.engine.name),
                            format!("Give setting '{neutral}' a `name:` in engines/{}.yaml.", pool.engine.name),
                        )
                        .on(f.path.clone()),
                    );
                }
            }
            // A number format other than the checkpoint's is nothing the pod
            // template says.
            for f in self.fields(&format!("pools.{p}.precision")).into_iter().filter(|f| self.mine(&f.path)) {
                if f.value.as_str() == Some("checkpoint") {
                    self.read(w, &f.path);
                } else {
                    w.refuse(
                        Refusal::new(
                            CANNOT_CARRY,
                            format!("pool '{p}' sets '{}' to {}, and nothing {} starts says so", f.path, f.value, self.s.target),
                            "a setting of the engine's record that carries the number format into its launch".to_string(),
                            format!("engine '{}' starts with no such setting", pool.engine.name),
                            format!("Write the number format as a setting engines/{}.yaml spells, or leave `precision:` out.", pool.engine.name),
                        )
                        .on(f.path.clone()),
                    );
                }
            }
            let devices = format!("pools.{p}.runs-on.devices");
            let shared = self.value(&devices).and_then(Value::as_array).is_some_and(|d| d.iter().any(|x| x.get("share").is_some()));
            if shared && self.mine(&devices) {
                w.unrendered(&devices, "a share of a device is not asked for: each pod asks for whole devices by the class's name");
            } else {
                self.read(w, &devices);
            }
        }
        for work in &self.rd.works {
            if !work.pools.iter().any(|p| self.rendered(p)) {
                continue;
            }
            let base = format!("work.{}", work.name);
            let why = work.pools.iter().find_map(|p| unwritten.get(p).and_then(|l| l.get("runs")));
            for path in self.s.assigned.iter().filter(|x| matches(&base, x)) {
                match why {
                    Some(why) if path[base.len()..] == *".kind" => w.unrendered(path, why),
                    _ => self.read(w, path),
                }
            }
        }
    }

    fn count_fields(&self, w: &mut Writer, pinned: bool) {
        for pool in &self.pools {
            let p = &pool.name;
            self.read(w, &format!("replicas.pools.{p}.at-least"));
            for f in ["at-most", "follows"] {
                self.carry(w, &format!("replicas.pools.{p}.{f}"), Piece::Controller, "roles start at `at-least`; the controller is the one writer of every count after that");
            }
        }
        if pinned {
            self.read(w, "replicas.ratio");
        } else {
            self.carry(w, "replicas.ratio", Piece::Controller, "a ratio with room in it is kept by the controller scaling each role");
        }
        self.carry(w, "replicas.devices-at-most", Piece::Controller, "the controller keeps the sum of the roles' devices under the bound");
        self.carry(w, "promises", Piece::Observer, "the observer measures what the deployment promised");
    }

    fn route_fields(&self, w: &mut Writer) {
        let mut walked = false;
        for step in &self.rd.route.steps {
            let path = format!("route.then.{}->{}", step.from, step.to);
            if self.fields(&path).is_empty() {
                continue;
            }
            if self.routable(&step.from, &step.to) {
                self.read(w, &path);
            } else if self.mode == Mode::Native {
                let kind = |x: &str| self.kind_of(x).unwrap_or_else(|| "no kind".to_string());
                w.refuse(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!(
                            "{}'s gateway routes no step from work '{}' ({}) on one role to '{}' ({}) on another",
                            self.s.target,
                            step.from,
                            kind(&step.from),
                            step.to,
                            kind(&step.to)
                        ),
                        format!("a role of a kind {} spells handing on to a role of the kind after it", self.record.file),
                        format!("it spells {}", spelled_kinds(self.record)),
                        "Render in staged mode, where the walker in front of the gateway carries the step.".to_string(),
                    )
                    .on(path.clone()),
                );
            } else {
                walked = true;
                self.carry(w, &path, Piece::Walker, "the gateway cannot pair these roles: the walker in front of it sends the request on");
            }
        }
        if self.rd.route.steps.is_empty() {
            // No step: the work a request starts at answers it.
            self.read(w, "route.then");
        }
        for f in ["starts-at", "answers-from"] {
            if walked {
                self.carry(w, &format!("route.{f}"), Piece::Walker, "the walker in front of the gateway takes each request through the route");
            } else {
                self.read(w, &format!("route.{f}"));
            }
        }
        self.carry(w, "route.admits", Piece::Gateway, "the gateway piece lets requests in: no surviving file shows an admission line of the target's");
        self.carry(w, "route.when-the-picker-is-down", Piece::Gateway, "the gateway piece answers for a picker that cannot answer");
        for c in &self.rd.route.choosers {
            let path = format!("route.chooses-by.{}", c.scorer);
            let why = match self.spelled("scorers", &c.scorer, "strategy") {
                Some(s) => format!("scorer '{}' is the gateway's '{s}' strategy, chosen per request or by a model config annotation no surviving file places", c.scorer),
                None => format!("the gateway has no strategy spelled for scorer '{}'", c.scorer),
            };
            if !self.fields(&path).is_empty() {
                w.unrendered(&path, &why);
            }
        }
    }

    /// The drain every role is given: `(seconds, changes)` when every change
    /// that drains says how long, and they agree.
    fn drain(&self) -> Option<(u64, Vec<String>)> {
        let mut seconds: BTreeSet<u64> = BTreeSet::new();
        let mut changes = Vec::new();
        for c in &self.rd.changes {
            if c.in_flight.as_deref().unwrap_or("drain") != "drain" {
                continue;
            }
            let s = c.drain_within.as_deref().and_then(duration_seconds)?;
            seconds.insert(s);
            changes.push(c.does.clone());
        }
        match seconds.into_iter().collect::<Vec<_>>().as_slice() {
            [one] => Some((*one, changes)),
            _ => None,
        }
    }

    fn state_fields(&self, w: &mut Writer, drain: Option<&(u64, Vec<String>)>) {
        for h in &self.rd.hand_offs {
            let path = format!("hand-offs.{}", h.name);
            let fails = self.text(&format!("{path}.on-failure")).as_deref() == Some("fail");
            // Inside one unit the engine hands it on itself, and fails as
            // one; between two roles the gateway's pair routing does, and a
            // failed first leg fails the request (pd-disaggregation.po:216).
            let inside = h.within.as_deref().is_some_and(|p| self.rendered(p));
            let paired = matches!((&h.from, &h.to), (Some(a), Some(b)) if self.pair(a, b));
            if fails && (inside || paired) {
                for f in ["on-failure", "stale-at-most", "from", "to", "within", "carries"] {
                    self.read(w, &format!("{path}.{f}"));
                }
            } else {
                self.carry(w, &path, Piece::Walker, "the gateway pairs no roles for this hand-off, or fails it otherwise than it asks: the walker carries it");
            }
        }
        for k in &self.rd.keeps {
            let path = format!("keeps.{}", k.name);
            self.carry(w, &format!("{path}.kept-apart-by"), Piece::Gateway, "the gateway piece keeps tenants' kept state apart");
            if k.home.as_deref().is_none_or(|h| self.rendered(h)) {
                // The engines this target starts keep it in place: what they
                // hold is never older than what they last wrote.
                self.read(w, &format!("{path}.stale-at-most"));
            }
        }
        let drained: BTreeSet<&String> = drain.map(|(_, cs)| cs.iter().collect()).unwrap_or_default();
        for c in &self.rd.changes {
            let path = format!("changes.{}", c.does);
            if drained.contains(&c.does) {
                self.read(w, &format!("{path}.in-flight"));
                self.read(w, &format!("{path}.drain-within"));
            } else {
                self.carry(w, &path, Piece::EngineAgent, "the engine agent makes the change while serving, with its in-flight policy");
            }
        }
    }
}

fn spelled_kinds(record: &TargetRecord) -> String {
    let kinds: Vec<String> = record
        .spellings
        .get("work-kinds")
        .map(|m| {
            m.iter()
                .map(|(k, v)| match v.get("hands-to") {
                    Some(t) => format!("'{k}' handing on to '{t}'"),
                    None => format!("'{k}'"),
                })
                .collect()
        })
        .unwrap_or_default();
    if kinds.is_empty() { "no kind".to_string() } else { kinds.join(", ") }
}

/// A duration as whole seconds, rounded up: `120s`, `2m`, `1h`, `500ms`.
fn duration_seconds(text: &str) -> Option<u64> {
    let t = text.trim();
    let digits = t.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(t.len());
    let (number, unit) = t.split_at(digits);
    let n: f64 = number.parse().ok()?;
    let scale = match unit.trim() {
        "ms" => 0.001,
        "s" | "" => 1.0,
        "m" | "min" => 60.0,
        "h" => 3600.0,
        _ => return None,
    };
    let s = (n * scale).ceil();
    (s >= 0.0 && s.is_finite()).then_some(s as u64)
}

/// `r` as a fraction of small whole numbers, if it is one.
fn fraction(r: f64) -> Option<(i64, i64)> {
    if r <= 0.0 || !r.is_finite() {
        return None;
    }
    (1..=64i64).find_map(|d| {
        let n = (r * d as f64).round();
        ((r * d as f64 - n).abs() < 1e-9 && n >= 1.0).then(|| reduce(n as i64, d))
    })
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

fn lcm(a: i64, b: i64) -> i64 {
    if a == 0 || b == 0 { 0 } else { (a / gcd(a, b) * b).abs() }
}

fn reduce(n: i64, d: i64) -> (i64, i64) {
    let g = gcd(n, d).max(1);
    (n / g, d / g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_as_whole_seconds() {
        assert_eq!(duration_seconds("120s"), Some(120));
        assert_eq!(duration_seconds("2m"), Some(120));
        assert_eq!(duration_seconds("500ms"), Some(1));
        assert_eq!(duration_seconds("unbounded"), None);
    }

    #[test]
    fn a_pinned_ratio_reads_as_whole_roles() {
        assert_eq!(fraction(0.5), Some((1, 2)));
        assert_eq!(fraction(4.0), Some((4, 1)));
        assert_eq!(fraction(0.75), Some((3, 4)));
        assert_eq!(fraction(std::f64::consts::PI), None);
    }
}
