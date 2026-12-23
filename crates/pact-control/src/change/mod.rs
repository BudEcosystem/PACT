//! **Live change** (docs/102 §8): the diff of a target revision against what
//! is observed running, the classes it falls into, drift, fencing and fault
//! replacement (slice S6); and the planner that turns a diff and a gate
//! decision into one DAG of phase-tagged ops, with its holds, supersede and
//! restore (slice S7).
//!
//! The diff is always taken from OBSERVED state, never from the previous
//! revision's spec (docs/102 §15 test 14). The tables it reads — classes,
//! topology, drift families, writers, fencing — are rows of
//! `spec/serving-change.yaml`.
//!
//! Owners: S6 ([`diff`], and its submodules `diff`, `classes`, `drift`,
//! `fence`, `fault`) and S7 ([`plan`], [`holds`], and its submodules `plan`,
//! `dag`, `holds`, `simulate`, `supersede`, `restore`). The foundation wrote
//! the types and the stubs; each slice adds public submodules only below its
//! own marker at the end of this file.

use std::collections::BTreeSet;
use std::time::Duration;

use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Value, json};

use crate::Refusal;
use crate::agent::VerbCall;
use crate::gate::{GateDecision, GateNeed};
use crate::observed::Observed;

/// Every refusal of a list, as JSON, sorted by rule, path and what it says.
pub fn refusals_json(refusals: &[Refusal]) -> Value {
    let mut r: Vec<&Refusal> = refusals.iter().collect();
    r.sort_by(|a, b| (a.rule, &a.path, &a.fact).cmp(&(b.rule, &b.path, &b.fact)));
    Value::Array(r.iter().map(|x| x.to_json()).collect())
}

fn sorted(v: &[String]) -> Vec<String> {
    let mut v = v.to_vec();
    v.sort();
    v
}

/// The change-classes kernel (`spec/kernel.yaml` `kernels.change-classes`,
/// docs/102 §8.1): routing, admission, counts, an engine verb, a unit
/// replacement, topology, state carried across, platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    R,
    A,
    C,
    E,
    U,
    T,
    S,
    P,
}

impl Class {
    pub const ALL: [Class; 8] = [Class::R, Class::A, Class::C, Class::E, Class::U, Class::T, Class::S, Class::P];
    pub const WORDS: &'static [&'static str] = &["R", "A", "C", "E", "U", "T", "S", "P"];

    pub fn word(self) -> &'static str {
        match self {
            Class::R => "R",
            Class::A => "A",
            Class::C => "C",
            Class::E => "E",
            Class::U => "U",
            Class::T => "T",
            Class::S => "S",
            Class::P => "P",
        }
    }

    pub fn from_word(word: &str) -> Option<Class> {
        Class::ALL.into_iter().find(|c| c.word() == word.trim())
    }
}

/// One revision, by its three names.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct RevisionRef {
    /// `sha256:` of the deployment.
    pub spec: String,
    /// The lock's digest.
    pub lock: Option<String>,
    /// The revision label.
    pub short: String,
}

impl RevisionRef {
    /// The revision `rd` compiles to under `lock`.
    pub fn of(rd: &ResolvedDeployment, lock: &Lock) -> RevisionRef {
        RevisionRef {
            spec: rd.revision.spec.clone(),
            lock: Some(lock.digest.clone()),
            short: lock.short(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"spec": self.spec, "lock": self.lock, "short": self.short})
    }
}

/// One field that differs between what runs and the target.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldChange {
    pub path: String,
    pub running: Option<Value>,
    pub target: Option<Value>,
    pub bound_at: String,
    pub class: Class,
    /// The pools it touches, sorted.
    pub pools: Vec<String>,
}

/// What happens to one unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitAction {
    Keep,
    Build,
    Replace,
    Retire,
}

impl UnitAction {
    pub const WORDS: &'static [&'static str] = &["keep", "build", "replace", "retire"];

    pub fn word(self) -> &'static str {
        match self {
            UnitAction::Keep => "keep",
            UnitAction::Build => "build",
            UnitAction::Replace => "replace",
            UnitAction::Retire => "retire",
        }
    }
}

/// One unit of the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitChange {
    pub unit: String,
    pub pool: String,
    /// The revision label it runs at, or will.
    pub at: String,
    pub action: UnitAction,
    pub why: String,
}

/// How kept state crosses to the target revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MoveHow {
    /// Moved by `kv.export`/`kv.import`.
    Move,
    /// Recomputed by the target.
    Replay,
}

impl MoveHow {
    pub const WORDS: &'static [&'static str] = &["move", "replay"];

    pub fn word(self) -> &'static str {
        match self {
            MoveHow::Move => "move",
            MoveHow::Replay => "replay",
        }
    }
}

/// One kept state carried across (class S).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Migration {
    pub keep: String,
    pub how: MoveHow,
    /// A move through a lossy packing: the gate is owed.
    pub lossy: bool,
    pub why: String,
}

/// What `on-drift` says to do (`spec/schema.yaml` `deployment.on-drift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OnDrift {
    Revert,
    AdoptAsProposal,
    AlertOnly,
}

impl OnDrift {
    pub const ALL: [OnDrift; 3] = [OnDrift::Revert, OnDrift::AdoptAsProposal, OnDrift::AlertOnly];
    pub const WORDS: &'static [&'static str] = &["revert", "adopt-as-proposal", "alert-only"];

    pub fn word(self) -> &'static str {
        match self {
            OnDrift::Revert => "revert",
            OnDrift::AdoptAsProposal => "adopt-as-proposal",
            OnDrift::AlertOnly => "alert-only",
        }
    }

    pub fn from_word(word: &str) -> Option<OnDrift> {
        OnDrift::ALL.into_iter().find(|d| d.word() == word.trim())
    }
}

/// A write PACT did not make (docs/102 §8.6).
#[derive(Debug, Clone, PartialEq)]
pub struct DriftEvent {
    pub path: String,
    pub stored: Value,
    pub observed: Value,
    /// A family of `spec/serving-change.yaml` `drift-families`.
    pub family: String,
    pub on_drift: OnDrift,
    pub written_by: Option<String>,
}

/// The diff of a target revision against what is observed running.
#[derive(Debug, Clone, PartialEq)]
pub struct Diff {
    pub deployment: String,
    pub target: RevisionRef,
    /// The revisions observed running, sorted.
    pub running: Vec<RevisionRef>,
    /// Sorted by path.
    pub changes: Vec<FieldChange>,
    pub classes: BTreeSet<Class>,
    pub topology: bool,
    /// Edge ids, sorted.
    pub edges_added: Vec<String>,
    pub edges_removed: Vec<String>,
    /// Sorted by unit.
    pub units: Vec<UnitChange>,
    /// Sorted by keep.
    pub migrations: Vec<Migration>,
    /// Sorted by path.
    pub drift: Vec<DriftEvent>,
    pub refusals: Vec<Refusal>,
}

impl Diff {
    /// Keys in one order, every list sorted by its key.
    pub fn to_json(&self) -> Value {
        let mut running: Vec<&RevisionRef> = self.running.iter().collect();
        running.sort();
        let mut changes: Vec<&FieldChange> = self.changes.iter().collect();
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        let mut units: Vec<&UnitChange> = self.units.iter().collect();
        units.sort_by(|a, b| (&a.unit, &a.at).cmp(&(&b.unit, &b.at)));
        let mut migrations: Vec<&Migration> = self.migrations.iter().collect();
        migrations.sort_by(|a, b| a.keep.cmp(&b.keep));
        let mut drift: Vec<&DriftEvent> = self.drift.iter().collect();
        drift.sort_by(|a, b| a.path.cmp(&b.path));
        json!({
            "deployment": self.deployment,
            "target": self.target.to_json(),
            "running": running.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
            "classes": self.classes.iter().map(|c| c.word()).collect::<Vec<_>>(),
            "topology": self.topology,
            "changes": changes.iter().map(|c| json!({
                "path": c.path,
                "running": c.running,
                "target": c.target,
                "bound-at": c.bound_at,
                "class": c.class.word(),
                "pools": sorted(&c.pools),
            })).collect::<Vec<_>>(),
            "edges-added": sorted(&self.edges_added),
            "edges-removed": sorted(&self.edges_removed),
            "units": units.iter().map(|u| json!({
                "unit": u.unit,
                "pool": u.pool,
                "at": u.at,
                "action": u.action.word(),
                "why": u.why,
            })).collect::<Vec<_>>(),
            "migrations": migrations.iter().map(|m| json!({
                "keep": m.keep,
                "how": m.how.word(),
                "lossy": m.lossy,
                "why": m.why,
            })).collect::<Vec<_>>(),
            "drift": drift.iter().map(|d| json!({
                "path": d.path,
                "stored": d.stored,
                "observed": d.observed,
                "family": d.family,
                "on-drift": d.on_drift.word(),
                "written-by": d.written_by,
            })).collect::<Vec<_>>(),
            "refusals": refusals_json(&self.refusals),
        })
    }
}

/// The diff of `target` (locked by `target_lock`) against `observed`.
///
/// S6: [`diff::diff`]. With the catalogue, [`diff::diff_with`] and
/// [`diff::EngineFacts::from_catalogue`] may move kept state
/// (`kv.export`/`kv.import` listed); without it a kept store is only replayed.
pub fn diff(target: &ResolvedDeployment, target_lock: &Lock, observed: &Observed) -> Diff {
    diff::diff(target, target_lock, observed)
}

/// Which change goes first when two race (`spec/serving-change.yaml`
/// `fencing.priority`), highest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Fault,
    Rollback,
    Rollout,
    Scaling,
    Optimisation,
}

impl Priority {
    pub const ALL: [Priority; 5] = [Priority::Fault, Priority::Rollback, Priority::Rollout, Priority::Scaling, Priority::Optimisation];
    pub const WORDS: &'static [&'static str] = &["fault", "rollback", "rollout", "scaling", "optimisation"];

    pub fn word(self) -> &'static str {
        match self {
            Priority::Fault => "fault",
            Priority::Rollback => "rollback",
            Priority::Rollout => "rollout",
            Priority::Scaling => "scaling",
            Priority::Optimisation => "optimisation",
        }
    }

    pub fn from_word(word: &str) -> Option<Priority> {
        Priority::ALL.into_iter().find(|p| p.word() == word.trim())
    }
}

/// How a revision takes over (`revision.plan`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlanKind {
    Surge,
    Interleaved,
    Refuse,
}

impl PlanKind {
    pub const WORDS: &'static [&'static str] = &["surge", "interleaved", "refuse"];

    pub fn word(self) -> &'static str {
        match self {
            PlanKind::Surge => "surge",
            PlanKind::Interleaved => "interleaved",
            PlanKind::Refuse => "refuse",
        }
    }
}

/// The plan-ops kernel (`spec/kernel.yaml` `kernels.plan-ops`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OpKind {
    Reserve,
    BuildPool,
    Verify,
    Gate,
    ShiftSplit,
    Drain,
    Rebuild,
    Retire,
    Verb,
    Rotate,
    Release,
}

impl OpKind {
    pub const ALL: [OpKind; 11] = [
        OpKind::Reserve,
        OpKind::BuildPool,
        OpKind::Verify,
        OpKind::Gate,
        OpKind::ShiftSplit,
        OpKind::Drain,
        OpKind::Rebuild,
        OpKind::Retire,
        OpKind::Verb,
        OpKind::Rotate,
        OpKind::Release,
    ];
    pub const WORDS: &'static [&'static str] = &["reserve", "build-pool", "verify", "gate", "shift-split", "drain", "rebuild", "retire", "verb", "rotate", "release"];

    pub fn word(self) -> &'static str {
        match self {
            OpKind::Reserve => "reserve",
            OpKind::BuildPool => "build-pool",
            OpKind::Verify => "verify",
            OpKind::Gate => "gate",
            OpKind::ShiftSplit => "shift-split",
            OpKind::Drain => "drain",
            OpKind::Rebuild => "rebuild",
            OpKind::Retire => "retire",
            OpKind::Verb => "verb",
            OpKind::Rotate => "rotate",
            OpKind::Release => "release",
        }
    }
}

/// `revision.when-unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhenUnknown {
    #[default]
    Hold,
    RestorePrevious,
}

impl WhenUnknown {
    pub const WORDS: &'static [&'static str] = &["hold", "restore-previous"];

    pub fn word(self) -> &'static str {
        match self {
            WhenUnknown::Hold => "hold",
            WhenUnknown::RestorePrevious => "restore-previous",
        }
    }
}

/// `revision.on-stall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnStall {
    RestorePrevious,
    #[default]
    Hold,
}

impl OnStall {
    pub const WORDS: &'static [&'static str] = &["restore-previous", "hold"];

    pub fn word(self) -> &'static str {
        match self {
            OnStall::RestorePrevious => "restore-previous",
            OnStall::Hold => "hold",
        }
    }
}

/// How one held value is compared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Comparator {
    LessThan(f64),
    MoreThan(f64),
    /// A promise that must stay kept.
    Kept,
}

impl Comparator {
    pub fn to_json(self) -> Value {
        match self {
            Comparator::LessThan(x) => json!({"less-than": x}),
            Comparator::MoreThan(x) => json!({"more-than": x}),
            Comparator::Kept => json!({"kept": true}),
        }
    }
}

/// One condition of `revision.holds-if` (or `sheds-when`, `falls-back-when`).
#[derive(Debug, Clone, PartialEq)]
pub struct HoldCondition {
    /// The measured value or promise word it is about.
    pub name: String,
    pub over: Option<String>,
    /// A member of the statistics kernel.
    pub statistic: String,
    pub at: Option<String>,
    pub comparator: Comparator,
}

impl HoldCondition {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "over": self.over,
            "statistic": self.statistic,
            "at": self.at,
            "compare": self.comparator.to_json(),
        })
    }
}

/// One op of the global op DAG.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanOp {
    /// `o1…`, in a topological order whose ties break by (phase, pool, unit).
    pub id: String,
    pub op: OpKind,
    pub class: Option<Class>,
    pub pools: Vec<String>,
    pub units: Vec<String>,
    /// The revision label it acts at.
    pub revision: String,
    /// The ops it waits for, by id.
    pub after: Vec<String>,
    /// The target objects it applies, as `<target>/<kind>/<name>`.
    pub objects: Vec<String>,
    /// What must be observed before the next op.
    pub checks: Vec<String>,
    pub gate: Option<GateNeed>,
    pub dark: bool,
    /// The shares of a ramp.
    pub steps: Vec<f64>,
    pub holds_if: Vec<HoldCondition>,
    pub at_least_samples: Option<u64>,
    pub when_unknown: Option<WhenUnknown>,
    /// `drain`, `migrate` or `abort`.
    pub in_flight: Option<String>,
    pub drain_within: Option<String>,
    /// The instances it restarts or takes away: those a rebuild replaces,
    /// and every instance of another revision that the objects it applies
    /// restart (the render's `disturbs`, folded in by the planner).
    pub disturbs: Vec<String>,
    /// The fence generation it is written under.
    pub fence: Option<u64>,
    pub verb: Option<VerbCall>,
    /// For a `build-pool`, `rebuild` or `verify`: pool → the target
    /// revision's instances of it once the op has been applied. A build
    /// applies its objects with each pool's replica count set to this (not
    /// the render's floor), and a verify waits for this many ready.
    pub replicas: std::collections::BTreeMap<String, u64>,
}

/// The check a `reserve` op names one instance by whose devices it holds
/// (`holds-devices(<instance id>)`): see [`PlanOp::holds_devices`].
pub const HOLDS_DEVICES: &str = "holds-devices";

impl PlanOp {
    /// The instances whose devices a `reserve` op holds, sorted: each is
    /// drained by the plan (or was drained before it) and taken over by one
    /// of its rebuilds, and from the moment that rebuild frees them the
    /// devices are the plan's — held under the reserve's fence, never free
    /// for another build — until the plan's `release` (docs/102 §8.4:
    /// "held from the first step; never a read").
    ///
    /// Carried in `checks` as `holds-devices(<instance id>)` (the planner's
    /// convention for what an op must have observed of it, as
    /// `finish-within(…)` and `verdict(…)` are) and printed by
    /// [`PlanOp::to_json`] as its own key, `holds-devices`, only when the op
    /// holds any; deviation S8-D1 in the slice's notes.
    pub fn holds_devices(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .checks
            .iter()
            .filter_map(|c| c.strip_prefix(HOLDS_DEVICES)?.strip_prefix('(')?.strip_suffix(')'))
            .map(str::to_string)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Hold the devices of `instances` too (see [`PlanOp::holds_devices`]).
    pub fn hold_devices<I: IntoIterator<Item = String>>(&mut self, instances: I) {
        let mut ids = self.holds_devices();
        ids.extend(instances);
        ids.sort();
        ids.dedup();
        self.checks.retain(|c| !c.starts_with(&format!("{HOLDS_DEVICES}(")));
        self.checks.extend(ids.into_iter().map(|id| format!("{HOLDS_DEVICES}({id})")));
    }

    pub fn to_json(&self) -> Value {
        let held = self.holds_devices();
        let checks: Vec<&String> = self.checks.iter().filter(|c| !c.starts_with(&format!("{HOLDS_DEVICES}("))).collect();
        let mut v = json!({
            "id": self.id,
            "op": self.op.word(),
            "class": self.class.map(Class::word),
            "pools": sorted(&self.pools),
            "units": sorted(&self.units),
            "revision": self.revision,
            "after": sorted(&self.after),
            "objects": sorted(&self.objects),
            "checks": checks,
            "gate": self.gate.map(GateNeed::word),
            "dark": self.dark,
            "steps": self.steps,
            "holds-if": self.holds_if.iter().map(HoldCondition::to_json).collect::<Vec<_>>(),
            "at-least-samples": self.at_least_samples,
            "when-unknown": self.when_unknown.map(WhenUnknown::word),
            "in-flight": self.in_flight,
            "drain-within": self.drain_within,
            "disturbs": sorted(&self.disturbs),
            "fence": self.fence,
            "replicas": self.replicas,
            "verb": self.verb.as_ref().map(|v| json!({
                "verb": v.verb,
                "shape": v.shape.word(),
                "needs-first": v.needs_first,
                "if-pre-empted": v.if_pre_empted,
                "on-lease-expiry": v.on_lease_expiry,
                "reversible": v.reversible,
            })),
        });
        if !held.is_empty()
            && let Some(o) = v.as_object_mut()
        {
            o.insert(HOLDS_DEVICES.to_string(), json!(held));
        }
        v
    }
}

/// Where a plan stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ready,
    Held { at: String, why: String },
    Refused,
}

impl Status {
    pub const WORDS: &'static [&'static str] = &["ready", "held", "refused"];

    pub fn word(&self) -> &'static str {
        match self {
            Status::Ready => "ready",
            Status::Held { .. } => "held",
            Status::Refused => "refused",
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Status::Held { at, why } => json!({"status": "held", "at": at, "why": why}),
            other => json!({"status": other.word()}),
        }
    }
}

/// One change, planned.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub deployment: String,
    pub target: RevisionRef,
    pub kind: PlanKind,
    pub priority: Priority,
    pub classes: BTreeSet<Class>,
    pub gate: GateDecision,
    /// In id order.
    pub ops: Vec<PlanOp>,
    /// The invariants every op keeps (`capacity-at-least`, …).
    pub keeps_true: Vec<String>,
    /// For an interleaved plan, how many units are replaced at a time.
    pub k: Option<u64>,
    pub on_stall: OnStall,
    pub finish_within: Option<String>,
    pub status: Status,
    pub flags: Vec<String>,
    pub refusals: Vec<Refusal>,
}

impl Plan {
    /// Keys in one order, ops in id order, every other list sorted.
    pub fn to_json(&self) -> Value {
        json!({
            "deployment": self.deployment,
            "target": self.target.to_json(),
            "kind": self.kind.word(),
            "priority": self.priority.word(),
            "classes": self.classes.iter().map(|c| c.word()).collect::<Vec<_>>(),
            "status": self.status.to_json(),
            "gate": self.gate.to_json(),
            "ops": self.ops.iter().map(PlanOp::to_json).collect::<Vec<_>>(),
            "keeps-true": sorted(&self.keeps_true),
            "k": self.k,
            "on-stall": self.on_stall.word(),
            "finish-within": self.finish_within,
            "flags": sorted(&self.flags),
            "refusals": refusals_json(&self.refusals),
        })
    }
}

/// What the planner reads.
pub struct PlanInput<'a> {
    pub target: &'a ResolvedDeployment,
    pub lock: &'a Lock,
    /// The target revision rendered on every target of the set.
    pub renders: &'a pact_render::RenderSet,
    pub observed: &'a Observed,
    pub diff: &'a Diff,
    pub gate: &'a GateDecision,
}

/// The plan of one change: one DAG of phase-tagged ops across every target.
///
/// S7: [`plan::plan`] (every verb a unit replacement); [`plan::plan_with`]
/// takes the verb realisation and a rollback's options, [`restore::plan`]
/// plans a revision that `restores:` another.
pub fn plan(input: &PlanInput) -> Plan {
    plan::plan(input)
}

/// Whether an op may advance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advance {
    Advance,
    Hold { why: String },
    Stall { why: String },
}

/// Whether `op` may advance, given what is observed and how long it has run.
///
/// S7: [`holds::holds`].
pub fn holds(op: &PlanOp, observed: &Observed, elapsed: Duration) -> Advance {
    holds::holds(op, observed, elapsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kernel_word_is_its_variants_word() {
        assert_eq!(Class::ALL.map(Class::word).to_vec(), Class::WORDS.to_vec());
        assert_eq!(OpKind::ALL.map(OpKind::word).to_vec(), OpKind::WORDS.to_vec());
        assert_eq!(Priority::ALL.map(Priority::word).to_vec(), Priority::WORDS.to_vec());
        assert_eq!(OnDrift::ALL.map(OnDrift::word).to_vec(), OnDrift::WORDS.to_vec());
        assert!(Priority::Fault < Priority::Rollback, "a fault goes first");
    }

    /// Mutation, measured: `observed::stale` not checking the stored output
    /// fails this test.
    #[test]
    fn a_diff_never_guesses_what_a_unit_runs() {
        let rd = ResolvedDeployment::default();
        let lock = Lock::default();
        let mut o = Observed::default();
        o.slice.units.push(pact_loader::serving::resolved::ObservedUnit {
            unit: "u".into(),
            revision: Some("0123456789ab".into()),
            ..Default::default()
        });
        let d = diff(&rd, &lock, &o);
        assert_eq!(
            d.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(),
            [crate::observed::STALE],
            "a unit whose revision is not stored is never guessed at"
        );
        assert_eq!(d.to_json()["refusals"][0]["rule"], json!(crate::observed::STALE));
    }
}

// ---- S6 submodules ----
pub mod classes;
pub mod diff;
pub mod drift;
pub mod fault;
pub mod fence;

// ---- S8 (phases 5-6) submodules ----
pub mod airgap;
pub mod capacity;
pub mod keep;
pub mod members;

// ---- S7 submodules ----
pub mod dag;
pub mod holds;
pub mod plan;
pub mod restore;
pub mod simulate;
pub mod supersede;
