//! **The simulator** (docs/102 §8.2, §8.5; plan §4.7): a pure model of what
//! each op of a plan does to an observed state, and the invariants a plan
//! must keep after every op.
//!
//! The planner uses it to choose (a surge is checked, an interleaved plan's
//! `k` is the largest whose simulation keeps every invariant), and the tests
//! use it to run a plan op by op, stop it at any boundary, write the state
//! back as an [`Observed`], and plan again from there (supersede, resume).
//! Nothing here applies anything: an op's effect is what the target would
//! report once it had been applied.
//!
//! # Units and instances
//!
//! An observed unit (`units[]` of the observed state) is one unit template of
//! one pool at one revision, with `replicas` instances of which `ready` are
//! ready. The simulator counts instances: an op's `units` name instances as
//! `<unit id>@<revision>/<n>` ([`instance_id`]), so "drain k units" names k
//! of them. Written back, instances fold into one observed unit per unit id,
//! revision and drained flag.
//!
//! # The invariants ([`check`])
//!
//! For every revision traffic is sent to (a share above 0):
//!
//! - `at-least-one(role:<pool>)` — each of its pools has a ready, undrained
//!   instance (a pool kept across the change serves every revision);
//! - `route-consistent-with-runs` — each work on its route runs on such a pool;
//!
//! and for the deployment as a whole:
//!
//! - `ratio-bounded(<of>:<to> within [lo, hi])` — the target's `replicas.ratio`
//!   while the target is sent traffic;
//! - `capacity-at-least(n)` — the instances serving traffic are at least the
//!   smaller of the old and the new revision's `at-least` sums;
//! - `devices-within(<class>)` — no device class is asked for more than is free.
//!
//! # Devices held for a rebuild
//!
//! A `reserve` op that names instances under `holds-devices`
//! ([`PlanOp::holds_devices`]) holds their devices for the plan: when the
//! rebuild that takes one over removes it, its devices go to
//! [`State::held`] (per class), never to `free`. Only a rebuild takes held
//! devices (before free ones); a `reserve` of units to build beside, and so
//! another pool's build, takes free devices only. The plan's `release`
//! gives what is still held back to `free`. Written back as an observed
//! state, held devices count as free: a plan that stops lets the next one
//! reserve them again.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{ObservedUnit, ResolvedDeployment};
use serde_json::Value;

use super::{OpKind, PlanOp};
use crate::observed::{Capacity, Fence, Observed, StoredRevision};

/// The name an instance of unit `unit` at revision `revision` is given in an
/// op's `units`: `<unit id>@<revision>/<n>`.
pub fn instance_id(unit: &str, revision: &str, n: u32) -> String {
    format!("{unit}@{revision}/{n}")
}

/// `(unit id, revision, n)` of an instance name; `None` for a name that is
/// not one.
pub fn parse_instance(id: &str) -> Option<(String, String, u32)> {
    let (head, n) = id.rsplit_once('/')?;
    let (unit, revision) = head.rsplit_once('@')?;
    Some((unit.to_string(), revision.to_string(), n.parse().ok()?))
}

/// What one instance of a unit takes, and of which pool it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitShape {
    pub pool: String,
    /// `(device class, devices one instance takes of it)`, one for each
    /// assignment group of the pool, in the order members are dealt over
    /// them (the class given more members first, then by id; the renderers
    /// deal the same way, [`pact_loader::serving::resolved::assign::split`]).
    /// Devices are the group's own `devices-per-member` — every member of a
    /// unit made of unlike members counted — times the share of a device it
    /// asks for, rounded up to whole devices.
    pub groups: Vec<(String, u64)>,
}

impl UnitShape {
    /// The class and devices instance `n` (from 1) takes.
    pub fn takes(&self, n: u32) -> (String, i64) {
        let k = self.groups.len().max(1);
        self.groups
            .get((n.max(1) as usize - 1) % k)
            .map_or_else(|| ("devices".to_string(), 0), |(c, d)| (c.clone(), *d as i64))
    }

    /// The shape of `pool` from its groups `(id, class, devices per member,
    /// members at least, share)`; `else_devices` when it has none.
    fn of(pool: String, mut groups: Vec<(String, String, u64, i64, Option<f64>)>, else_devices: u64) -> UnitShape {
        groups.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
        let mut groups: Vec<(String, u64)> = groups
            .into_iter()
            .map(|(_, class, devices, _, share)| {
                let whole = share.filter(|s| *s > 0.0 && *s < 1.0).map_or(devices, |s| (devices as f64 * s - 1e-9).ceil() as u64);
                (class, whole)
            })
            .collect();
        if groups.is_empty() {
            groups.push(("devices".to_string(), else_devices));
        }
        UnitShape { pool, groups }
    }
}

/// The pools of one revision and the works its route walks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RevisionShape {
    /// Pool → the works it runs.
    pub pools: BTreeMap<String, Vec<String>>,
    /// Pool → its `at-least` (1 when unwritten).
    pub floors: BTreeMap<String, i64>,
    /// The works on its route.
    pub route: BTreeSet<String>,
}

/// One `replicas.ratio` line of the target.
#[derive(Debug, Clone, PartialEq)]
pub struct Ratio {
    pub of: String,
    pub to: String,
    pub at_least: Option<f64>,
    pub at_most: Option<f64>,
}

impl Ratio {
    /// How it is named in `keeps-true`.
    pub fn name(&self) -> String {
        let n = |x: Option<f64>| x.map_or_else(|| "any".to_string(), |v| format!("{v}"));
        format!("ratio-bounded({}:{} within [{}, {}])", self.of, self.to, n(self.at_least), n(self.at_most))
    }
}

/// What the simulator knows of the change: every unit's shape, every
/// revision's pools, which pools are kept across, and the invariants.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    /// The target revision's label.
    pub target: String,
    /// Labels that count as the target (a rollback's restored revision).
    pub equivalent: BTreeSet<String>,
    /// Unit id → shape: the first revision's that has the unit, for the
    /// pool a unit id belongs to. What one instance takes is read from
    /// [`Context::shape`], by revision.
    pub shapes: BTreeMap<String, UnitShape>,
    /// `(unit id, revision label)` → shape: a unit id names the same pool
    /// in every revision, and what one of its instances takes may differ
    /// between them (devices per pod, pods).
    pub by_revision: BTreeMap<(String, String), UnitShape>,
    /// Revision label → its shape.
    pub revisions: BTreeMap<String, RevisionShape>,
    /// The target's unit id of each of its pools.
    pub target_units: BTreeMap<String, String>,
    /// Pools whose units are kept across the change: they serve every revision.
    pub kept: BTreeSet<String>,
    pub ratios: Vec<Ratio>,
    /// `capacity-at-least(n)`; `None` when nothing ran before.
    pub capacity_at_least: Option<u64>,
    /// What the target stores as, written into `running` once it has units.
    pub target_stored: StoredRevision,
}

impl Context {
    /// The context of moving `observed` to `target` (labelled `short`).
    pub fn new(target: &ResolvedDeployment, short: &str, target_stored: StoredRevision, observed: &Observed) -> Context {
        let mut c = Context {
            target: short.to_string(),
            equivalent: BTreeSet::from([short.to_string()]),
            target_stored,
            ..Context::default()
        };
        for s in &observed.running {
            let (shapes, rev) = shape_of_stored(s);
            for (id, shape) in shapes {
                c.by_revision.insert((id.clone(), s.short.clone()), shape.clone());
                c.shapes.entry(id).or_insert(shape);
            }
            c.revisions.insert(s.short.clone(), rev);
        }
        let (shapes, rev) = shape_of_target(target);
        for (id, shape) in shapes {
            c.target_units.insert(shape.pool.clone(), id.clone());
            c.by_revision.insert((id.clone(), short.to_string()), shape.clone());
            c.shapes.insert(id, shape);
        }
        c.revisions.insert(short.to_string(), rev);
        c.ratios = ratios_of(target);
        c
    }

    /// Whether `label` is the target (or counts as it).
    pub fn is_target(&self, label: &str) -> bool {
        self.equivalent.contains(label)
    }

    /// What one instance of `unit` at `revision` takes: that revision's own
    /// shape of it (the target's, for a label that counts as the target and
    /// stores none), else the unit's first known shape.
    pub fn shape(&self, unit: &str, revision: &str) -> Option<&UnitShape> {
        self.by_revision
            .get(&(unit.to_string(), revision.to_string()))
            .or_else(|| {
                self.is_target(revision)
                    .then(|| self.by_revision.get(&(unit.to_string(), self.target.clone())))
                    .flatten()
            })
            .or_else(|| self.shapes.get(unit))
    }

    /// Every invariant this change keeps, by name, sorted.
    pub fn invariants(&self, serving: &BTreeSet<String>) -> Vec<String> {
        let mut out = BTreeSet::new();
        for r in serving.iter().chain(std::iter::once(&self.target)) {
            if let Some(shape) = self.revisions.get(r) {
                for p in shape.pools.keys() {
                    out.insert(format!("at-least-one(role:{p})"));
                }
            }
        }
        out.insert("route-consistent-with-runs".to_string());
        for r in &self.ratios {
            out.insert(r.name());
        }
        if let Some(n) = self.capacity_at_least {
            out.insert(format!("capacity-at-least({n})"));
        }
        out.into_iter().collect()
    }
}

fn i64_of(v: Option<&Value>) -> Option<i64> {
    v.and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
}

fn shape_of_pool_json(p: &Value) -> Option<(String, UnitShape)> {
    let pool = p.get("name")?.as_str()?.to_string();
    let unit = p.get("unit")?;
    let id = unit.get("id")?.as_str()?.to_string();
    let pods = i64_of(unit.get("pods")).unwrap_or(1).max(1) as u64;
    let per = i64_of(unit.get("devices-per-pod")).unwrap_or(0).max(0) as u64;
    let groups = p
        .get("assignment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|g| {
            let word = |k: &str| g.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            (
                word("id"),
                word("class"),
                i64_of(g.get("devices-per-member")).map_or(pods * per, |n| n.max(0) as u64),
                i64_of(g.get("members-at-least")).unwrap_or(0),
                g.get("share").and_then(Value::as_f64),
            )
        })
        .collect();
    Some((id, UnitShape::of(pool, groups, pods * per)))
}

fn route_works_json(compiled: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(route) = compiled.get("route") else {
        return out;
    };
    for key in ["starts-at", "answers-from"] {
        if let Some(w) = route.get(key).and_then(Value::as_str) {
            out.insert(w.to_string());
        }
    }
    for s in route.get("steps").and_then(Value::as_array).into_iter().flatten() {
        for key in ["from", "to"] {
            if let Some(w) = s.get(key).and_then(Value::as_str) {
                out.insert(w.to_string());
            }
        }
    }
    out
}

fn shape_of_stored(s: &StoredRevision) -> (Vec<(String, UnitShape)>, RevisionShape) {
    let mut shapes = Vec::new();
    let mut rev = RevisionShape {
        route: route_works_json(&s.compiled),
        ..RevisionShape::default()
    };
    for p in s.pools() {
        let Some((id, shape)) = shape_of_pool_json(&p) else {
            continue;
        };
        let runs: Vec<String> = p
            .get("runs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|w| w.as_str().map(str::to_string))
            .collect();
        let floor = i64_of(p.get("replicas").and_then(|r| r.get("at-least"))).unwrap_or(1);
        rev.pools.insert(shape.pool.clone(), runs);
        rev.floors.insert(shape.pool.clone(), floor);
        shapes.push((id, shape));
    }
    (shapes, rev)
}

/// The unit shapes and the revision shape of a resolved deployment.
pub fn shape_of_target(rd: &ResolvedDeployment) -> (Vec<(String, UnitShape)>, RevisionShape) {
    let mut shapes = Vec::new();
    let mut route = BTreeSet::new();
    route.extend(rd.route.starts_at.iter().cloned());
    route.extend(rd.route.answers_from.iter().cloned());
    for s in &rd.route.steps {
        route.insert(s.from.clone());
        route.insert(s.to.clone());
    }
    let mut rev = RevisionShape {
        route,
        ..RevisionShape::default()
    };
    for p in &rd.pools {
        let groups = p
            .assignment
            .iter()
            .map(|g| (g.id.clone(), g.class.clone(), g.devices_per_member, g.members_at_least.unwrap_or(0), g.share))
            .collect();
        shapes.push((
            p.unit.id.clone(),
            UnitShape::of(p.name.clone(), groups, p.unit.pods.max(1) * p.unit.devices_per_pod),
        ));
        rev.pools.insert(p.name.clone(), p.runs.clone());
        rev.floors.insert(p.name.clone(), p.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1));
    }
    (shapes, rev)
}

fn ratios_of(rd: &ResolvedDeployment) -> Vec<Ratio> {
    let Some(f) = rd.field("replicas.ratio") else {
        return Vec::new();
    };
    let items: Vec<&Value> = match &f.value {
        Value::Array(a) => a.iter().collect(),
        v @ Value::Object(_) => vec![v],
        _ => Vec::new(),
    };
    let mut out: Vec<Ratio> = items
        .into_iter()
        .filter_map(|v| {
            Some(Ratio {
                of: v.get("of")?.as_str()?.to_string(),
                to: v.get("to")?.as_str()?.to_string(),
                at_least: v.get("at-least").and_then(Value::as_f64),
                at_most: v.get("at-most").and_then(Value::as_f64),
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.of, &a.to).cmp(&(&b.of, &b.to)));
    out
}

/// One running instance of a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    pub unit: String,
    pub pool: String,
    pub revision: String,
    pub n: u32,
    pub ready: bool,
    pub drained: bool,
    pub generation: Option<u64>,
}

impl Instance {
    pub fn id(&self) -> String {
        instance_id(&self.unit, &self.revision, self.n)
    }

    /// Ready and not drained: it takes traffic its revision is sent.
    pub fn serving(&self) -> bool {
        self.ready && !self.drained
    }
}

/// The simulated state: instances, the split, free devices and the fence.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Sorted by (revision, unit, n).
    pub instances: Vec<Instance>,
    /// Revision label → share; empty means "by serving capacity".
    pub shares: BTreeMap<String, f64>,
    /// Device class → free devices (below 0 when over-asked).
    pub free: BTreeMap<String, i64>,
    pub total: BTreeMap<String, u64>,
    pub fence: Option<u64>,
    /// Pools whose old instances a build restarted in place (its objects
    /// are theirs: the render's `disturbs`): from then on the pool's
    /// instances serve what is routed to it, whatever their revision, as a
    /// kept pool's do.
    pub in_place: BTreeSet<String>,
    /// Device class → devices the plan's reserve holds for its rebuilds:
    /// freed by removing an instance it holds, taken by a rebuild only.
    pub held: BTreeMap<String, i64>,
    /// The instances whose devices the plan's reserve holds, not yet freed.
    pub holding: BTreeSet<String>,
}

impl State {
    /// The state `observed` reports.
    pub fn read(observed: &Observed, ctx: &Context) -> State {
        let mut next: BTreeMap<(String, String), u32> = BTreeMap::new();
        let mut instances = Vec::new();
        // Instances are numbered in one order whatever order the rows were
        // written in: by unit, revision, serving before drained, generation,
        // role and counts.
        // A unit's leader and worker rows are one unit ([`super::members`]).
        let units = super::members::folded(&observed.slice.units);
        let mut rows: Vec<&ObservedUnit> = units.iter().collect();
        rows.sort_by(|a, b| {
            (&a.unit, &a.revision, a.drained, a.generation, &a.role, &a.mode, a.replicas, a.ready, a.restarts).cmp(&(
                &b.unit,
                &b.revision,
                b.drained,
                b.generation,
                &b.role,
                &b.mode,
                b.replicas,
                b.ready,
                b.restarts,
            ))
        });
        for u in rows {
            let revision = u.revision.clone().unwrap_or_default();
            let pool = u
                .pool
                .clone()
                .or_else(|| ctx.shapes.get(&u.unit).map(|s| s.pool.clone()))
                .unwrap_or_default();
            let replicas = u.replicas.unwrap_or(1).max(u.ready.unwrap_or(0)).max(0) as u32;
            let ready = u.ready.map_or(replicas, |r| r.max(0) as u32);
            let counter = next.entry((u.unit.clone(), revision.clone())).or_insert(0);
            for i in 0..replicas {
                *counter += 1;
                instances.push(Instance {
                    unit: u.unit.clone(),
                    pool: pool.clone(),
                    revision: revision.clone(),
                    n: *counter,
                    ready: i < ready,
                    drained: u.drained,
                    generation: u.generation,
                });
            }
        }
        let mut s = State {
            instances,
            shares: observed.slice.split_shares.iter().filter(|(_, v)| *v > 0.0).cloned().collect(),
            free: observed.capacity.iter().map(|(k, c)| (k.clone(), c.free as i64)).collect(),
            total: observed.capacity.iter().map(|(k, c)| (k.clone(), c.total)).collect(),
            fence: observed.fence.as_ref().map(|f| f.generation).max(observed.generation_seen),
            in_place: BTreeSet::new(),
            held: BTreeMap::new(),
            holding: BTreeSet::new(),
        };
        s.sort();
        if s.shares.is_empty() {
            s.shares = s.by_capacity();
        }
        s
    }

    fn sort(&mut self) {
        self.instances.sort_by(|a, b| (&a.revision, &a.unit, a.n).cmp(&(&b.revision, &b.unit, b.n)));
    }

    /// Shares by serving capacity: each revision's serving instances over all.
    fn by_capacity(&self) -> BTreeMap<String, f64> {
        let mut n: BTreeMap<String, f64> = BTreeMap::new();
        for i in self.instances.iter().filter(|i| i.serving()) {
            *n.entry(i.revision.clone()).or_insert(0.0) += 1.0;
        }
        let total: f64 = n.values().sum();
        if total > 0.0 {
            for v in n.values_mut() {
                *v /= total;
            }
        }
        n
    }

    /// The revisions traffic is sent to.
    pub fn serving_revisions(&self) -> BTreeSet<String> {
        self.shares.iter().filter(|(_, v)| **v > 0.0).map(|(k, _)| k.clone()).collect()
    }

    /// The share sent to the target (and what counts as it).
    pub fn target_share(&self, ctx: &Context) -> f64 {
        self.shares.iter().filter(|(k, _)| ctx.is_target(k)).map(|(_, v)| *v).sum()
    }

    /// Serving instances of pool `pool` that serve revision `revision`.
    pub fn serving_for(&self, ctx: &Context, revision: &str, pool: &str) -> usize {
        self.instances
            .iter()
            .filter(|i| i.serving() && i.pool == pool)
            .filter(|i| {
                i.revision == revision
                    || ctx.kept.contains(pool)
                    || self.in_place.contains(pool)
                    || (ctx.is_target(revision) && ctx.is_target(&i.revision))
            })
            .count()
    }

    /// The highest instance number of `unit` at `revision`.
    pub fn last_n(&self, unit: &str, revision: &str) -> u32 {
        self.instances.iter().filter(|i| i.unit == unit && i.revision == revision).map(|i| i.n).max().unwrap_or(0)
    }

    /// The state written back over `base`: units folded per unit, revision
    /// and drained flag; the split; free devices; the fence; and the
    /// target's stored compile output in `running` once it has units.
    pub fn write(&self, base: &Observed, ctx: &Context) -> Observed {
        let mut o = base.clone();
        let mut folded: BTreeMap<(String, String, bool), ObservedUnit> = BTreeMap::new();
        for i in &self.instances {
            let u = folded.entry((i.unit.clone(), i.revision.clone(), i.drained)).or_insert_with(|| ObservedUnit {
                unit: i.unit.clone(),
                revision: Some(i.revision.clone()),
                pool: Some(i.pool.clone()),
                drained: i.drained,
                generation: i.generation,
                replicas: Some(0),
                ready: Some(0),
                restarts: Some(0),
                ..ObservedUnit::default()
            });
            u.replicas = Some(u.replicas.unwrap_or(0) + 1);
            if i.ready {
                u.ready = Some(u.ready.unwrap_or(0) + 1);
            }
            u.generation = u.generation.max(i.generation);
        }
        o.slice.units = folded.into_values().collect();
        o.slice.split_shares = self.shares.iter().filter(|(_, v)| **v > 0.0).map(|(k, v)| (k.clone(), *v)).collect();
        let mut classes: BTreeSet<&String> = self.free.keys().collect();
        classes.extend(self.held.keys());
        for class in classes {
            let total = self.total.get(class).copied().unwrap_or(0);
            let free = self.free.get(class).copied().unwrap_or(0) + self.held.get(class).copied().unwrap_or(0).max(0);
            o.capacity.insert(
                class.clone(),
                Capacity {
                    free: free.max(0) as u64,
                    total,
                },
            );
        }
        if let Some(g) = self.fence {
            o.generation_seen = Some(g);
            let holder = o.fence.as_ref().map_or_else(|| "pact".to_string(), |f| f.holder.clone());
            let lease_until = o.fence.as_ref().map_or(o.taken_at, |f| f.lease_until);
            o.fence = Some(Fence {
                generation: g,
                holder,
                lease_until,
            });
        }
        let labels: BTreeSet<&str> = self.instances.iter().map(|i| i.revision.as_str()).collect();
        if labels.contains(ctx.target.as_str()) && !o.running.iter().any(|r| r.short == ctx.target) {
            o.running.push(ctx.target_stored.clone());
            o.running.sort_by(|a, b| a.short.cmp(&b.short));
        }
        o
    }
}

/// Relabel the kept pools' instances, and those of a revision that counts as
/// the target (a rollback's restored one), to the target: the target's
/// objects are applied over them without a restart.
fn relabel(state: &mut State, ctx: &Context, generation: Option<u64>) {
    let mut moved: Vec<Instance> = Vec::new();
    state.instances.retain(|i| {
        let restored = ctx.is_target(&i.revision) && i.revision != ctx.target;
        if (ctx.kept.contains(&i.pool) && !ctx.is_target(&i.revision)) || restored {
            moved.push(i.clone());
            false
        } else {
            true
        }
    });
    for mut i in moved {
        i.n = state.last_n(&i.unit, &ctx.target) + 1;
        i.revision = ctx.target.clone();
        i.generation = generation.or(i.generation);
        state.instances.push(i);
        state.sort();
    }
}

/// The device class and devices instance `n` of `unit` at `revision` takes.
pub fn devices_of(ctx: &Context, unit: &str, revision: &str, n: u32) -> (String, i64) {
    ctx.shape(unit, revision).map_or_else(|| ("devices".to_string(), 0), |s| s.takes(n))
}

/// Apply `op` to `state`. A shift-split is applied up to and including step
/// `step` (all its steps when `None`).
pub fn apply(op: &PlanOp, state: &mut State, ctx: &Context, step: Option<usize>) {
    let generation = op.fence.or(state.fence);
    match op.op {
        OpKind::Reserve => {
            state.fence = state.fence.max(op.fence);
            state.holding.extend(op.holds_devices());
            for id in &op.units {
                if let Some((unit, revision, n)) = parse_instance(id) {
                    let (class, n) = devices_of(ctx, &unit, &revision, n);
                    *state.free.entry(class).or_insert(0) -= n;
                }
            }
        }
        OpKind::BuildPool => {
            // What the objects it applies restart over a running revision
            // (the render's `disturbs`, folded in by the planner) goes first.
            restarted_in_place(state, &op.disturbs);
            remove(state, ctx, &op.disturbs);
            add(state, ctx, &op.units, generation);
            if ctx.is_target(&op.revision) {
                relabel(state, ctx, generation);
            }
        }
        OpKind::Rebuild => {
            restarted_in_place(state, &op.disturbs);
            remove(state, ctx, &op.disturbs);
            // Held devices first: they are the plan's, for its rebuilds.
            for id in &op.units {
                if let Some((unit, revision, n)) = parse_instance(id) {
                    let (class, n) = devices_of(ctx, &unit, &revision, n);
                    let held = state.held.entry(class.clone()).or_insert(0);
                    let from_held = n.min((*held).max(0));
                    *held -= from_held;
                    *state.free.entry(class).or_insert(0) -= n - from_held;
                }
            }
            state.held.retain(|_, n| *n > 0);
            add(state, ctx, &op.units, generation);
            if ctx.is_target(&op.revision) {
                relabel(state, ctx, generation);
            }
        }
        OpKind::Drain => {
            let ids: BTreeSet<&String> = op.units.iter().collect();
            for i in state.instances.iter_mut() {
                if ids.contains(&i.id()) {
                    i.drained = true;
                }
            }
        }
        OpKind::Retire => remove(state, ctx, &op.units),
        OpKind::ShiftSplit => {
            let at = step.map_or(op.steps.len(), |s| (s + 1).min(op.steps.len()));
            let Some(share) = op.steps.get(at.wrapping_sub(1)).copied() else {
                return;
            };
            shift(state, &op.revision, share);
            if ctx.is_target(&op.revision) {
                relabel(state, ctx, generation);
            }
        }
        OpKind::Verb => {
            if ctx.is_target(&op.revision) {
                relabel(state, ctx, generation);
            }
        }
        OpKind::Release => {
            // The reservation ends: what it still holds is free again.
            for (class, n) in std::mem::take(&mut state.held) {
                *state.free.entry(class).or_insert(0) += n;
            }
            state.holding.clear();
        }
        OpKind::Verify | OpKind::Gate | OpKind::Rotate => {}
    }
    state.shares.retain(|r, v| *v > 0.0 || state.instances.iter().any(|i| &i.revision == r));
}

/// The pools of the serving instances among `ids`: a build restarts them in
/// place (a drained instance it takes over serves nothing).
fn restarted_in_place(state: &mut State, ids: &[String]) {
    let ids: BTreeSet<&String> = ids.iter().collect();
    let pools: Vec<String> = state.instances.iter().filter(|i| i.serving() && ids.contains(&i.id())).map(|i| i.pool.clone()).collect();
    state.in_place.extend(pools);
}

fn add(state: &mut State, ctx: &Context, ids: &[String], generation: Option<u64>) {
    for id in ids {
        let Some((unit, revision, n)) = parse_instance(id) else {
            continue;
        };
        if state.instances.iter().any(|i| i.unit == unit && i.revision == revision && i.n == n) {
            continue;
        }
        let pool = ctx.shapes.get(&unit).map(|s| s.pool.clone()).unwrap_or_default();
        state.instances.push(Instance {
            unit,
            pool,
            revision,
            n,
            ready: true,
            drained: false,
            generation,
        });
    }
    state.sort();
}

fn remove(state: &mut State, ctx: &Context, ids: &[String]) {
    let ids: BTreeSet<&String> = ids.iter().collect();
    let mut freed: Vec<(String, (String, i64))> = Vec::new();
    state.instances.retain(|i| {
        if ids.contains(&i.id()) {
            freed.push((i.id(), devices_of(ctx, &i.unit, &i.revision, i.n)));
            false
        } else {
            true
        }
    });
    for (id, (class, n)) in freed {
        // An instance the reserve holds frees its devices to the plan.
        if state.holding.remove(&id) {
            *state.held.entry(class).or_insert(0) += n;
        } else {
            *state.free.entry(class).or_insert(0) += n;
        }
    }
}

/// Send `share` of traffic to `revision`, the rest to the others in the
/// proportion they had.
fn shift(state: &mut State, revision: &str, share: f64) {
    let others: Vec<(String, f64)> = state.shares.iter().filter(|(k, _)| k.as_str() != revision).map(|(k, v)| (k.clone(), *v)).collect();
    let mut sum: f64 = others.iter().map(|(_, v)| v).sum();
    let mut weights = others.clone();
    if sum <= 0.0 {
        let caps = state.by_capacity();
        weights = others.iter().map(|(k, _)| (k.clone(), caps.get(k).copied().unwrap_or(0.0))).collect();
        sum = weights.iter().map(|(_, v)| v).sum();
    }
    let rest = (1.0 - share).max(0.0);
    for (k, w) in weights {
        let v = if sum > 0.0 { rest * w / sum } else { 0.0 };
        state.shares.insert(k, v);
    }
    state.shares.insert(revision.to_string(), share);
}

/// The invariants `state` breaks, by name, sorted.
pub fn check(state: &State, ctx: &Context) -> Vec<String> {
    let mut broken = BTreeSet::new();
    let serving = state.serving_revisions();
    for r in &serving {
        let Some(shape) = ctx.revisions.get(r).or_else(|| if ctx.is_target(r) { ctx.revisions.get(&ctx.target) } else { None }) else {
            continue;
        };
        for pool in shape.pools.keys() {
            if state.serving_for(ctx, r, pool) == 0 {
                broken.insert(format!("at-least-one(role:{pool})"));
            }
        }
        for work in &shape.route {
            let carried = shape
                .pools
                .iter()
                .any(|(pool, runs)| runs.iter().any(|w| w == work) && state.serving_for(ctx, r, pool) > 0);
            if !carried {
                broken.insert("route-consistent-with-runs".to_string());
            }
        }
    }
    if state.target_share(ctx) > 0.0 {
        for ratio in &ctx.ratios {
            let of = state.serving_for(ctx, &ctx.target, &ratio.of) as f64;
            let to = state.serving_for(ctx, &ctx.target, &ratio.to) as f64;
            let ok = to > 0.0 && ratio.at_least.is_none_or(|lo| of / to >= lo - 1e-9) && ratio.at_most.is_none_or(|hi| of / to <= hi + 1e-9);
            if !ok {
                broken.insert(ratio.name());
            }
        }
    }
    if let Some(n) = ctx.capacity_at_least {
        let serving_units = state
            .instances
            .iter()
            .filter(|i| i.serving() && (serving.contains(&i.revision) || ctx.kept.contains(&i.pool) || state.in_place.contains(&i.pool)))
            .count() as u64;
        if serving_units < n {
            broken.insert(format!("capacity-at-least({n})"));
        }
    }
    for (class, free) in &state.free {
        if *free < 0 {
            broken.insert(format!("devices-within({class})"));
        }
    }
    broken.into_iter().collect()
}

/// What running a plan's ops came to: the state after each, and the first
/// op after which an invariant broke.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub state: State,
    /// `(op id, invariants broken)` for every op after which one broke.
    pub broken: Vec<(String, Vec<String>)>,
}

/// Run `ops` from `start`, checking every invariant after each op.
pub fn run(ops: &[PlanOp], start: &State, ctx: &Context) -> Run {
    let mut state = start.clone();
    let mut broken = Vec::new();
    for op in ops {
        if op.op == OpKind::ShiftSplit {
            for s in 0..op.steps.len() {
                apply(op, &mut state, ctx, Some(s));
                let b = check(&state, ctx);
                if !b.is_empty() {
                    broken.push((op.id.clone(), b));
                }
            }
            continue;
        }
        apply(op, &mut state, ctx, None);
        let b = check(&state, ctx);
        if !b.is_empty() {
            broken.push((op.id.clone(), b));
        }
    }
    Run { state, broken }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_name_reads_back() {
        let id = instance_id("chat#pool/writers/unit", "3f2a9c1b7d4e", 7);
        assert_eq!(id, "chat#pool/writers/unit@3f2a9c1b7d4e/7");
        assert_eq!(parse_instance(&id), Some(("chat#pool/writers/unit".to_string(), "3f2a9c1b7d4e".to_string(), 7)));
        assert_eq!(parse_instance("no-instance"), None);
    }

    fn ctx() -> Context {
        let mut c = Context {
            target: "new".into(),
            equivalent: BTreeSet::from(["new".to_string()]),
            capacity_at_least: Some(2),
            ..Context::default()
        };
        c.shapes.insert("u-old".into(), UnitShape { pool: "together".into(), groups: vec![("g".into(), 2)] });
        c.shapes.insert("u-r".into(), UnitShape { pool: "readers".into(), groups: vec![("g".into(), 2)] });
        c.revisions.insert(
            "old".into(),
            RevisionShape {
                pools: BTreeMap::from([("together".to_string(), vec!["a".to_string(), "b".to_string()])]),
                floors: BTreeMap::from([("together".to_string(), 2)]),
                route: BTreeSet::from(["a".to_string(), "b".to_string()]),
            },
        );
        c.revisions.insert(
            "new".into(),
            RevisionShape {
                pools: BTreeMap::from([("readers".to_string(), vec!["a".to_string(), "b".to_string()])]),
                floors: BTreeMap::from([("readers".to_string(), 1)]),
                route: BTreeSet::from(["a".to_string(), "b".to_string()]),
            },
        );
        c
    }

    fn state() -> State {
        let mut s = State::default();
        for n in 1..=3 {
            s.instances.push(Instance {
                unit: "u-old".into(),
                pool: "together".into(),
                revision: "old".into(),
                n,
                ready: true,
                drained: false,
                generation: Some(1),
            });
        }
        s.shares.insert("old".into(), 1.0);
        s.free.insert("g".into(), 0);
        s
    }

    /// Mutation, measured: a drain that leaves its units serving keeps
    /// `capacity-at-least(2)` true and fails the second assertion.
    #[test]
    fn draining_below_the_capacity_floor_breaks_it() {
        let c = ctx();
        let mut s = state();
        assert!(check(&s, &c).is_empty());
        let drain = PlanOp {
            op: OpKind::Drain,
            units: vec![instance_id("u-old", "old", 3), instance_id("u-old", "old", 2)],
            revision: "old".into(),
            ..empty_op()
        };
        apply(&drain, &mut s, &c, None);
        assert_eq!(check(&s, &c), vec!["capacity-at-least(2)".to_string()]);
    }

    /// Mutation, measured: a shift that does not move the old share keeps
    /// `old` served with no unit after the retire, and fails the last
    /// assertion with `at-least-one(role:together)`.
    #[test]
    fn a_rebuild_frees_and_takes_devices_and_a_shift_moves_the_split() {
        let c = ctx();
        let mut s = state();
        let rebuild = PlanOp {
            op: OpKind::Rebuild,
            disturbs: vec![instance_id("u-old", "old", 3)],
            units: vec![instance_id("u-r", "new", 1)],
            revision: "new".into(),
            ..empty_op()
        };
        apply(&rebuild, &mut s, &c, None);
        assert_eq!(s.free["g"], 0);
        assert_eq!(s.instances.len(), 3);
        let to_new = PlanOp {
            op: OpKind::ShiftSplit,
            steps: vec![0.5, 1.0],
            revision: "new".into(),
            ..empty_op()
        };
        apply(&to_new, &mut s, &c, Some(0));
        assert_eq!(s.shares["new"], 0.5);
        apply(&to_new, &mut s, &c, None);
        assert_eq!(s.shares["new"], 1.0);
        let retire = PlanOp {
            op: OpKind::Retire,
            units: vec![instance_id("u-old", "old", 1), instance_id("u-old", "old", 2)],
            revision: "old".into(),
            ..empty_op()
        };
        apply(&retire, &mut s, &c, None);
        assert_eq!(s.free["g"], 4);
        assert!(!s.shares.contains_key("old"));
        assert_eq!(check(&s, &c), vec!["capacity-at-least(2)".to_string()], "one reader serves; the floor of two is broken");
    }

    /// Mutation, measured: numbering instances in the order the rows were
    /// written (no sort in `State::read`) fails this test.
    #[test]
    fn instances_are_numbered_the_same_whatever_order_the_rows_were_written_in() {
        let c = ctx();
        let row = |replicas: i64, drained: bool| ObservedUnit {
            unit: "u-old".into(),
            pool: Some("together".into()),
            revision: Some("old".into()),
            replicas: Some(replicas),
            ready: Some(replicas),
            drained,
            ..ObservedUnit::default()
        };
        let mut a = Observed::default();
        a.slice.units = vec![row(5, false), row(3, true)];
        let mut b = a.clone();
        b.slice.units.reverse();
        let (sa, sb) = (State::read(&a, &c), State::read(&b, &c));
        assert_eq!(sa.instances, sb.instances);
        let drained: Vec<u32> = sa.instances.iter().filter(|i| i.drained).map(|i| i.n).collect();
        assert_eq!(drained, vec![6, 7, 8], "serving instances are numbered first");
    }

    pub(crate) fn empty_op() -> PlanOp {
        PlanOp {
            id: "o1".into(),
            op: OpKind::Release,
            class: None,
            pools: Vec::new(),
            units: Vec::new(),
            revision: String::new(),
            after: Vec::new(),
            objects: Vec::new(),
            checks: Vec::new(),
            gate: None,
            dark: false,
            steps: Vec::new(),
            holds_if: Vec::new(),
            at_least_samples: None,
            when_unknown: None,
            in_flight: None,
            drain_within: None,
            disturbs: Vec::new(),
            fence: None,
            verb: None,
            replicas: BTreeMap::new(),
        }
    }
}
