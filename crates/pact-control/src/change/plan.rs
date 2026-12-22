//! **The planner** (docs/102 §8.2–§8.5; plan §4.7): one fixed search over the
//! primitive ops of the plan-ops kernel, whose inputs are data — the target
//! revision, its render on every target, what is observed, the diff and the
//! gate — and whose output is one DAG of phase-tagged ops that keeps every
//! invariant at every step, or a refusal naming the invariant and the
//! capacity fact.
//!
//! # Capacity decides the kind
//!
//! The devices the target needs that are not already running are, per target
//! pool, `(at-least − ready target units) × devices per unit`, per device
//! class. With `revision.plan` unwritten the plan is a **surge** when the
//! observed free devices cover that; otherwise it is **interleaved** when
//! some `k ≥ 1` keeps every invariant (the largest such `k`); otherwise it is
//! refused. `plan: refuse` refuses with its own reason, `plan: surge` refuses
//! rather than interleave, and `plan: interleaved` never surges.
//!
//! # The DAG
//!
//! A surge is `reserve` (fence = the observed generation + 1) → `build-pool`
//! (the render set's build objects) → `verify` (`routed-request`,
//! `hand-off-kv` when a walked cut edge exists, `gateway-acks` when a gateway
//! target renders) → `gate` (dark: before any shift) → `shift-split` (the
//! ramp, `holds-if`, `at-least-samples`, `when-unknown`) → `retire` (every
//! observed unit at another revision, by the `sessions` policy) →
//! `release`. An interleaved plan repeats `drain k old units → rebuild them as
//! target units → verify → shift by capacity share` until no old unit is
//! left; a dark gate with no surge capacity first builds a **reduced dark
//! unit** (one unit of each new pool) or refuses. Every op is checked by the
//! [`super::simulate`] model, so a plan that would break an invariant is
//! never printed as ready.
//!
//! The plan is read off observed state only: the units, shares, free devices
//! and fence it reports. Two plans of one target from one observed state are
//! byte-identical.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::{Phase, RenderSet};
use serde_json::Value;

use super::simulate::{self, Context, Instance, State, instance_id};
use super::{
    Class, Comparator, HoldCondition, OnStall, OpKind, Plan, PlanInput, PlanKind, PlanOp, Priority, RevisionRef, Status,
    UnitAction, WhenUnknown, dag, fence, supersede,
};
use crate::Refusal;
use crate::agent::{CallShape, VerbCall};
use crate::gate::{GateNeed, VerdictState};
use crate::observed::{Observed, StoredRevision};

/// No op sequence keeps every invariant within the devices there are.
pub const NO_PLAN: &str = "serving/no-plan-keeps-every-invariant";
/// The revision says `plan: refuse`: it is never changed while it serves.
pub const NEVER_LIVE: &str = "serving/a-revision-never-changed-live";
/// The revision says `plan: surge` and the free devices do not cover it.
pub const SURGE_WITHOUT_ROOM: &str = "serving/a-surge-with-no-room";
/// The revision splits traffic by workspace, which no op of this planner
/// carries.
pub const SPLIT_NOT_CARRIED: &str = "serving/a-split-the-planner-cannot-carry";

/// What a revision says of its own plan: `revision:` of the deployment, read
/// off the fields table (every field of it is consumed by the compiler).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `surge`, `interleaved` or `refuse`; `None`: the planner chooses.
    pub plan: Option<String>,
    /// Increasing, ending at 1; `[1]` when unwritten.
    pub ramp: Vec<f64>,
    /// Sorted by name.
    pub holds_if: Vec<HoldCondition>,
    pub at_least_samples: Option<u64>,
    pub when_unknown: WhenUnknown,
    pub on_stall: OnStall,
    pub finish_within: Option<String>,
    /// `at-next-op` or `after-finish`.
    pub when_superseded: String,
    pub restores: Option<String>,
    /// `drain`, `migrate`, `end` or `re-pin-at-turn-boundary`.
    pub sessions_then: String,
    pub sessions_up_to: Option<String>,
    /// `revision.keeps-previous-for`, as written; unwritten, the gate's
    /// detection horizon ([`super::keep`]).
    pub keeps_previous_for: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            plan: None,
            ramp: vec![1.0],
            holds_if: Vec::new(),
            at_least_samples: None,
            when_unknown: WhenUnknown::Hold,
            on_stall: OnStall::Hold,
            finish_within: None,
            when_superseded: "at-next-op".to_string(),
            restores: None,
            sessions_then: "drain".to_string(),
            sessions_up_to: None,
            keeps_previous_for: None,
        }
    }
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "yes" } else { "no" }.to_string()),
        _ => None,
    }
}

/// A threshold as written: `1%` (a share), a length of time (in seconds), or
/// a plain number.
pub fn threshold(written: &str) -> Option<f64> {
    let t = written.trim();
    if let Some(p) = t.strip_suffix('%') {
        return p.trim().parse::<f64>().ok().map(|x| x / 100.0);
    }
    if let Ok(x) = t.parse::<f64>() {
        return Some(x);
    }
    crate::duration(t).map(|d| d.as_secs_f64())
}

/// One `hold-condition` as a deployment writes it: `name` is the measured
/// value or promise it is about, `written` its own lines by name, and `fields`
/// the deployment's fields, whose promise of that name gives the line a
/// `kept: yes` is held to.
pub(crate) fn condition(name: &str, written: &BTreeMap<String, Value>, fields: &BTreeMap<String, Value>) -> HoldCondition {
    let t = |k: &str| written.get(k).and_then(text);
    let comparator = if let Some(x) = t("less-than").as_deref().and_then(threshold) {
        Comparator::LessThan(x)
    } else if let Some(x) = t("more-than").as_deref().and_then(threshold) {
        Comparator::MoreThan(x)
    } else {
        // `kept: yes` over a promise of the deployment: the promise's own
        // line, a ceiling unless the promise is a floor (`…-at-least`).
        match fields.get(&format!("promises.{name}")).and_then(text).as_deref().and_then(threshold) {
            Some(x) if name.ends_with("-at-least") => Comparator::MoreThan(x),
            Some(x) => Comparator::LessThan(x),
            None => Comparator::Kept,
        }
    };
    HoldCondition {
        name: name.to_string(),
        over: t("over"),
        statistic: t("statistic").unwrap_or_default(),
        at: t("at"),
        comparator,
    }
}

/// The revision settings of a fields table (path → value), as a stored
/// revision prints it or a resolved deployment holds it.
pub fn settings_of(fields: &BTreeMap<String, Value>) -> Settings {
    let mut s = Settings::default();
    let get = |p: &str| fields.get(p).and_then(text);
    s.plan = get("revision.plan");
    if let Some(Value::Array(steps)) = fields.get("revision.ramp") {
        let ramp: Vec<f64> = steps.iter().filter_map(Value::as_f64).collect();
        if !ramp.is_empty() {
            s.ramp = ramp;
        }
    }
    s.at_least_samples = fields.get("revision.at-least-samples").and_then(Value::as_u64);
    if get("revision.when-unknown").as_deref() == Some("restore-previous") {
        s.when_unknown = WhenUnknown::RestorePrevious;
    }
    if get("revision.on-stall").as_deref() == Some("restore-previous") {
        s.on_stall = OnStall::RestorePrevious;
    }
    s.finish_within = get("revision.finish-within");
    if let Some(w) = get("revision.when-superseded") {
        s.when_superseded = w;
    }
    s.restores = get("revision.restores");
    if let Some(t) = get("revision.sessions.then") {
        s.sessions_then = t;
    }
    s.sessions_up_to = get("revision.sessions.up-to");
    s.keeps_previous_for = get("revision.keeps-previous-for");
    let mut conditions: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    for (path, value) in fields {
        let Some(rest) = path.strip_prefix("revision.holds-if.") else {
            continue;
        };
        let Some((name, field)) = rest.rsplit_once('.') else {
            continue;
        };
        conditions.entry(name.to_string()).or_default().insert(field.to_string(), value.clone());
    }
    for (name, c) in conditions {
        s.holds_if.push(condition(&name, &c, fields));
    }
    s
}

/// The revision settings of a resolved deployment.
pub fn settings(rd: &ResolvedDeployment) -> Settings {
    settings_of(&rd.fields.iter().map(|f| (f.path.clone(), f.value.clone())).collect())
}

/// `rd` under `lock` as a running revision stores it.
pub fn stored_of(rd: &ResolvedDeployment, lock: &Lock) -> StoredRevision {
    StoredRevision {
        spec: rd.revision.spec.clone(),
        lock: Some(lock.digest.clone()),
        short: lock.short(),
        compiled: rd.to_json(),
        ..StoredRevision::default()
    }
}

/// How a verb is realised for a pool: what `agent::realise` answers.
pub type Realise<'a> = dyn Fn(&str, &str) -> Result<VerbCall, Refusal> + 'a;

/// What changes the planner's defaults.
#[derive(Default)]
pub struct Options<'a> {
    /// `(pool, verb) →` the call; unset, every verb is unsupported and its
    /// change a unit replacement.
    pub realise: Option<&'a Realise<'a>>,
    /// The label of a revision a rollback puts back: its units count as the
    /// target's.
    pub restored: Option<String>,
    /// For a rollback: `Some(true)` when the restored revision's verdict key
    /// still matches (gate-exempt), `Some(false)` when not (applied and
    /// flagged `ungated-rollback`).
    pub gate_exempt: Option<bool>,
    /// On a site whose profile says `egress: none`: what each pool's units
    /// need and what the site holds ([`super::airgap::site`], from a bundle
    /// verified by `bundle::verify`). A build or rebuild of a pool that
    /// needs an artefact the site does not hold is refused
    /// (`serving/an-artefact-the-site-does-not-hold`). `None`: not air-gapped,
    /// or not known — nothing is refused for it.
    pub site: Option<super::airgap::Site>,
    /// Device class → how many sessions one member keeps at once, the
    /// deployment's measurement's `per-class` ([`super::capacity::per_class`]).
    /// With the observed `sessions` metric it sizes `capacity-at-least`
    /// ([`super::capacity`]); `None`, the floors do.
    pub per_class: Option<BTreeMap<String, f64>>,
}

/// The plan of one change, every verb unsupported (a unit replacement).
pub fn plan(input: &PlanInput) -> Plan {
    plan_with(input, &Options::default())
}

/// The flag of a running revision whose lock's inputs nobody says: a model's
/// row, a site or an engine that moved under it is not seen.
pub const INPUTS_NOT_KNOWN: &str = "lock-inputs-not-known";

/// The observed generation the plan's fence goes above.
pub fn generation_of(observed: &Observed) -> u64 {
    observed.fence.as_ref().map(|f| f.generation).max(observed.generation_seen).unwrap_or(0).saturating_add(1)
}

fn obj_name(object_id: &str) -> String {
    object_id.split_once('#').map_or(object_id, |(_, rest)| rest).to_string()
}

/// The objects of every target with an op in `phase`, as
/// `<target>/<kind>/<name>`, sorted.
pub fn objects_in(renders: &RenderSet, phase: Phase) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for t in &renders.targets {
        for op in t.ops.iter().filter(|o| o.phase == phase) {
            out.insert(obj_name(&op.object));
        }
    }
    out.into_iter().collect()
}

/// Whether one of the targets is a gateway (its replicas acknowledge a
/// configuration generation).
fn renders_a_gateway(renders: &RenderSet) -> bool {
    renders
        .targets
        .iter()
        .any(|t| pact_render::renderer(&t.renderer).is_some_and(|r| r.kind() == pact_render::TargetKind::Gateway))
}

/// The plan of one change.
pub fn plan_with(input: &PlanInput, opts: &Options) -> Plan {
    let rd = input.target;
    let short = input.lock.short();
    let s = settings(rd);
    let priority = if s.restores.is_some() { Priority::Rollback } else { Priority::Rollout };
    let mut plan = Plan {
        deployment: rd.deployment.clone(),
        target: RevisionRef::of(rd, input.lock),
        kind: PlanKind::Surge,
        priority,
        classes: input.diff.classes.clone(),
        gate: input.gate.clone(),
        ops: Vec::new(),
        keeps_true: Vec::new(),
        k: None,
        on_stall: s.on_stall,
        finish_within: s.finish_within.clone(),
        status: Status::Ready,
        flags: Vec::new(),
        refusals: Vec::new(),
    };
    let mut refusals: Vec<Refusal> = input.diff.refusals.clone();
    refusals.extend(input.gate.refusals.iter().cloned());
    for t in &input.renders.targets {
        refusals.extend(t.refusals.iter().cloned());
    }
    if !refusals.is_empty() {
        return refused(plan, refusals);
    }

    let (verb_ops, _) = verbs(input, opts, &short, &mut plan.flags);
    let ctx = context(input, opts);
    let start = State::read(input.observed, &ctx);
    plan.keeps_true = ctx.invariants(&start.serving_revisions());
    if super::capacity::at_least(&ctx, &start, input.observed, opts.per_class.as_ref(), &at_most(rd)).from_floors {
        plan.flags.push(super::capacity::FROM_FLOORS.to_string());
    }

    // A record that moved under a running revision is seen in what its lock
    // pinned; where nobody says that, the plan says so.
    for r in input.observed.running.iter().filter(|r| r.short != short) {
        if input.observed.lock_inputs(&r.short).is_none() {
            plan.flags.push(format!("{INPUTS_NOT_KNOWN}:{}", r.short));
        }
    }

    let gate_op = gate_wanted(input, opts, &mut plan.flags);
    let b = Builder {
        input,
        ctx: &ctx,
        s: &s,
        generation: generation_of(input.observed),
        short: &short,
        gate: gate_op,
        verbs: verb_ops,
        render_units: render_units(input.renders),
    };

    let need = need_of(&ctx, &start);
    let fits = need.iter().all(|(class, n)| start.free.get(class).copied().unwrap_or(0) >= *n as i64);
    let has_work = !need.is_empty() || !leftovers(&ctx, &start).is_empty() || !b.verbs.is_empty() || start.target_share(&ctx) < 1.0;
    if s.plan.as_deref() == Some("refuse") && has_work {
        return refused(
            plan,
            vec![Refusal::new(
                NEVER_LIVE,
                format!("'{}' says `revision.plan: refuse`: it is never changed while it serves", rd.deployment),
                "a change of a running deployment".to_string(),
                format!("{} unit(s) run another revision", old_instances(&ctx, &start).len()),
                "Stop the deployment and start the new revision, or write `revision.plan: surge` or `interleaved`.".to_string(),
            )
            .on("revision.plan")],
        );
    }
    if let Some(r) = split_not_carried(rd, &ctx, &start) {
        return refused(plan, vec![r]);
    }
    let capacity = capacity_fact(&start, &need);
    let interleave = s.plan.as_deref() == Some("interleaved") || (!fits && s.plan.as_deref() != Some("surge"));
    if !interleave && !fits {
        return refused(
            plan,
            vec![Refusal::new(
                SURGE_WITHOUT_ROOM,
                format!("'{}' says `revision.plan: surge`, and the new pools cannot be built beside the old", rd.deployment),
                need_words(&need),
                capacity,
                "Free devices of that class, or leave `revision.plan` out so the planner may interleave.".to_string(),
            )
            .on("revision.plan")],
        );
    }

    let outcome = if interleave {
        interleaved(&b, &start, fits)
    } else {
        b.surge(&start).map(|ops| (ops, None))
    };
    match outcome {
        Ok((ops, k)) => {
            plan.kind = if interleave { PlanKind::Interleaved } else { PlanKind::Surge };
            plan.k = k;
            if k.is_some() && ops.iter().any(|o| o.dark && o.op == OpKind::Gate) {
                plan.flags.push("reduced-dark-unit".to_string());
            }
            plan.ops = ops;
        }
        Err(broken) => {
            let how = if interleave { "interleaving any number of units at a time" } else { "building the new pools beside the old" };
            return refused(
                plan,
                vec![Refusal::new(
                    NO_PLAN,
                    format!("No plan moves '{}' to {short} keeping every invariant at every step: {how} breaks {}", rd.deployment, broken.join(", ")),
                    format!("{}; it keeps {}", need_words(&need), broken.join(", ")),
                    capacity,
                    "Free devices of that class, or lower the floors (`replicas.pools.<pool>.at-least`) of the old or the new revision.".to_string(),
                )
                .on("revision.plan")],
            );
        }
    }

    // On a site with no way out, a build of a pool needing an artefact the
    // site does not hold cannot start: refused, naming the op and the file.
    if let Some(site) = &opts.site {
        let missing = super::airgap::refusals(&plan.ops, site);
        if !missing.is_empty() {
            return refused(plan, missing);
        }
    }

    // An in-flight plan whose build is done and not yet seen: plan nothing
    // from what is observed until it is.
    let stale = in_flight_stale(input.observed);
    if !stale.is_empty() {
        return refused(plan, stale);
    }
    // Every lease the plan's ops hold: refused where the clocks are not known
    // to agree, held behind a lease another holder has.
    let lease_held = match leases(&plan.ops, &ctx, input.observed) {
        Ok(held) => held,
        Err(r) => return refused(plan, vec![r]),
    };

    // Where it stands: one rollout per deployment, a rollback pre-empts, and
    // a gate whose verdict is not in holds the plan at the gate.
    let standing = supersede::standing(&short, &ctx.equivalent, plan.priority, input.observed);
    plan.flags.extend(standing.flags);
    if let Some(why) = standing.held {
        plan.status = Status::Held {
            at: plan.ops.first().map_or_else(|| "o1".to_string(), |o| o.id.clone()),
            why,
        };
    } else if let Some((at, why)) = lease_held {
        plan.status = Status::Held { at, why };
    } else if let Some(gate) = plan.ops.iter().find(|o| o.op == OpKind::Gate)
        && let Some(why) = gate_holds(&plan.gate)
    {
        plan.status = Status::Held { at: gate.id.clone(), why };
    }
    let wrong = dag::check(&plan);
    if !wrong.is_empty() {
        return refused(plan, wrong);
    }
    plan.flags.sort();
    plan.flags.dedup();
    plan
}

/// The ops whose writes hold a lease while they run (docs/102 §8.7 rules 5
/// and 12): every op that reserves, builds, drains, retires or calls a verb.
fn leased(kind: OpKind) -> bool {
    matches!(kind, OpKind::Reserve | OpKind::BuildPool | OpKind::Rebuild | OpKind::Drain | OpKind::Retire | OpKind::Verb)
}

/// Take every leased op's leases, in plan order, as [`fence::take`] does:
/// `Err` (`serving/a-lease-without-time-sync`) where the machines' clocks are
/// not known to agree; `Ok(Some((op, why)))` for the first op one of whose
/// leases another holder has (the plan is held there, taking none of that
/// op's leases); `Ok(None)` when every op's leases can be taken. The holder
/// is the fence's (the writer planning), or `pact` when no fence is held.
// A refusal is data, as `fence::take` returns it.
#[allow(clippy::result_large_err)]
fn leases(ops: &[PlanOp], ctx: &Context, observed: &Observed) -> Result<Option<(String, String)>, Refusal> {
    let holder = observed.fence.as_ref().map_or_else(|| "pact".to_string(), |f| f.holder.clone());
    for op in ops.iter().filter(|o| leased(o.op)) {
        let mut units: BTreeSet<String> = op
            .units
            .iter()
            .chain(op.disturbs.iter())
            .filter_map(|id| simulate::parse_instance(id).map(|(unit, _, _)| unit))
            .collect();
        if op.op == OpKind::Verb {
            units.extend(op.pools.iter().filter_map(|p| ctx.target_units.get(p).cloned()));
        }
        let units: Vec<String> = units.into_iter().collect();
        match fence::take(&units, &holder, observed.taken_at, observed, observed.taken_at) {
            Ok(_) => {}
            Err(r) if r.rule == fence::NO_TIME_SYNC => return Err(r.on("time-sync")),
            Err(r) => return Ok(Some((op.id.clone(), format!("{}; {}", r.fact, r.action)))),
        }
    }
    Ok(None)
}

/// The refusal of an observed state whose in-flight plan has done a build
/// that is not seen yet ([`crate::observed::stale`]), or that has done ops
/// and does not say which of them built units.
fn in_flight_stale(observed: &Observed) -> Vec<Refusal> {
    let Some(f) = &observed.in_flight else {
        return Vec::new();
    };
    match &f.builds {
        Some(builds) => crate::observed::stale(observed, builds)
            .into_iter()
            .filter(|r| r.fact.contains("no observed unit runs it"))
            .collect(),
        None if !f.done.is_empty() => vec![Refusal::new(
            crate::observed::STALE,
            format!(
                "the plan in flight to {} has done {} and does not say which of its ops built units",
                f.revision,
                f.done.join(", ")
            ),
            "`in-flight.builds`: the ids of its ops that build units, from its stored plan".to_string(),
            "not said".to_string(),
            "Write `builds:` under `in-flight:` from the stored plan, so a build done and not yet seen is never planned over.".to_string(),
        )
        .on("in-flight")],
        None => Vec::new(),
    }
}

/// `revision.splits-traffic` by workspace, read off the target's fields:
/// workspace → share.
pub fn workspace_split(rd: &ResolvedDeployment) -> BTreeMap<String, f64> {
    if rd.field("revision.splits-traffic.by").and_then(|f| f.value.as_str()) != Some("workspace") {
        return BTreeMap::new();
    }
    let prefix = "revision.splits-traffic.shares.";
    let mut out: BTreeMap<String, f64> = rd
        .fields
        .iter()
        .filter_map(|f| Some((f.path.strip_prefix(prefix)?.to_string(), f.value.as_f64()?)))
        .collect();
    if let Some(Value::Object(m)) = rd.field("revision.splits-traffic.shares").map(|f| f.value.clone()) {
        out.extend(m.iter().filter_map(|(w, v)| Some((w.clone(), v.as_f64()?))));
    }
    out
}

/// A split by workspace this planner cannot carry: it routes by no caller's
/// identity, so a plan that retires the previous revision would move a
/// workspace the split keeps on it onto the target (docs/101 §7.1, docs/102
/// §6.11: the gate does not run that workspace's suite).
fn split_not_carried(rd: &ResolvedDeployment, ctx: &Context, start: &State) -> Option<Refusal> {
    let kept: Vec<String> = workspace_split(rd).into_iter().filter(|(_, share)| *share < 1.0).map(|(w, _)| w).collect();
    if kept.is_empty() || old_instances(ctx, start).is_empty() {
        return None;
    }
    Some(
        Refusal::new(
            SPLIT_NOT_CARRIED,
            format!(
                "'{}' splits traffic by workspace, keeping {} on the previous revision, and this planner routes by no caller's identity: its plan would retire that revision and send them to {}",
                rd.deployment,
                kept.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", "),
                ctx.target
            ),
            "a plan that keeps the previous revision's units for the workspaces split onto it, routed by caller identity".to_string(),
            "a planner that moves every caller".to_string(),
            "Leave `revision.splits-traffic` out and hold the change until every bound workspace's suite passes, or move the workspaces by separate deployments.".to_string(),
        )
        .on("revision.splits-traffic"),
    )
}

/// Every Build-phase object of the render set (as `<target>/<kind>/<name>`)
/// → the unit ids applying it restarts over a running revision (its op's
/// `disturbs`, widened by the target's rollout coupling).
fn render_units(renders: &RenderSet) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for t in &renders.targets {
        for op in t.ops.iter().filter(|o| o.phase == Phase::Build) {
            out.entry(obj_name(&op.object)).or_default().extend(op.disturbs.iter().cloned());
        }
    }
    out
}

/// The simulator's context of a change: every unit's shape, every
/// revision's pools, the pools kept across, the invariants. What the planner
/// checks its plan against, and what a test runs it with.
pub fn context(input: &PlanInput, opts: &Options) -> Context {
    let short = input.lock.short();
    let mut ctx = Context::new(input.target, &short, stored_of(input.target, input.lock), input.observed);
    if let Some(r) = &opts.restored {
        ctx.equivalent.insert(r.clone());
    }
    let (_, replaced) = verbs(input, opts, &short, &mut Vec::new());
    ctx.kept = kept_pools(input, &ctx, &replaced);
    let start = State::read(input.observed, &ctx);
    let capacity = super::capacity::at_least(&ctx, &start, input.observed, opts.per_class.as_ref(), &at_most(input.target));
    ctx.capacity_at_least = capacity.n;
    // Under a known load the target is built to what the load needs of each
    // pool, not to its floor alone.
    if let Some(rev) = ctx.revisions.get_mut(&ctx.target) {
        for (pool, n) in capacity.target {
            rev.floors.insert(pool, n);
        }
    }
    ctx
}

/// The target's pool → its `replicas.pools.<p>.at-most`, where written.
fn at_most(rd: &ResolvedDeployment) -> BTreeMap<String, i64> {
    rd.pools
        .iter()
        .filter_map(|p| Some((p.name.clone(), p.replicas.as_ref()?.at_most?)))
        .collect()
}

fn refused(mut plan: Plan, refusals: Vec<Refusal>) -> Plan {
    plan.kind = PlanKind::Refuse;
    plan.status = Status::Refused;
    plan.ops.clear();
    plan.k = None;
    plan.refusals = refusals;
    plan.flags.sort();
    plan.flags.dedup();
    plan
}

/// Why the gate holds the plan, or `None` when its verdict lets it pass.
fn gate_holds(gate: &crate::gate::GateDecision) -> Option<String> {
    let mut why = match &gate.verdict {
        VerdictState::Passed | VerdictState::NotNeeded => String::new(),
        VerdictState::Missing => "the gate's verdict is missing: the bound workspaces' suites have not been run on this revision".to_string(),
        VerdictState::Failed { workspaces } => format!("the gate failed for {}", workspaces.join(", ")),
        VerdictState::Stale { why } => format!("the gate's verdict is stale: {why}"),
    };
    let mut held: Vec<&str> = gate.held.iter().map(|h| h.workspace.as_str()).collect();
    held.sort_unstable();
    if !held.is_empty() {
        if !why.is_empty() {
            why.push_str("; ");
        }
        why.push_str(&format!("held for {}", held.join(", ")));
    }
    if !gate.cannot_vouch.is_empty() {
        let mut c = gate.cannot_vouch.clone();
        c.sort();
        if !why.is_empty() {
            why.push_str("; ");
        }
        why.push_str(&format!("cannot vouch: {}", c.join(", ")));
    }
    (!why.is_empty()).then_some(why)
}

/// Whether the plan carries a gate op: a rollback carries none (gate-exempt
/// by key, or applied and flagged `ungated-rollback`).
fn gate_wanted(input: &PlanInput, opts: &Options, flags: &mut Vec<String>) -> Option<(GateNeed, bool)> {
    let restoring = settings(input.target).restores.is_some() || opts.restored.is_some();
    if restoring {
        flags.push(if opts.gate_exempt == Some(true) { "gate-exempt" } else { "ungated-rollback" }.to_string());
        return None;
    }
    (input.gate.need != GateNeed::None).then_some((input.gate.need, input.gate.dark))
}

/// The engine verbs of the change's class-E fields, each realised for its
/// pool; a verb with no call (or none named) makes that pool a unit
/// replacement.
///
/// Under a dark gate no verb is called in place: a verb changes units that
/// already serve, so its change could not be run against units no traffic
/// reaches. Its pool is a unit replacement instead, built, verified and
/// gated before any shift (flagged `verb-under-a-dark-gate:<pool>`).
fn verbs(input: &PlanInput, opts: &Options, short: &str, flags: &mut Vec<String>) -> (Vec<PlanOp>, BTreeSet<String>) {
    let mut ops: BTreeMap<(String, String), PlanOp> = BTreeMap::new();
    let mut replaced = BTreeSet::new();
    let restoring = settings(input.target).restores.is_some() || opts.restored.is_some();
    let dark = !restoring && input.gate.need != GateNeed::None && input.gate.dark;
    for change in input.diff.changes.iter().filter(|c| c.class == Class::E) {
        let named = input
            .target
            .changes
            .iter()
            .filter(|c| c.writes.as_deref().is_some_and(|w| change.path.starts_with(w)))
            .map(|c| (c.does.clone(), c.in_flight.clone(), c.drain_within.clone()))
            .next();
        for pool in &change.pools {
            let call = match (&named, opts.realise) {
                (Some((verb, _, _)), Some(realise)) => realise(pool, verb).ok().filter(|c| c.shape != CallShape::Unsupported),
                _ => None,
            };
            if dark && call.is_some() {
                flags.push(format!("verb-under-a-dark-gate:{pool}"));
            }
            match (call.filter(|_| !dark), &named) {
                (Some(call), Some((verb, in_flight, drain_within))) => {
                    let mut op = blank(OpKind::Verb, short);
                    op.class = Some(Class::E);
                    op.pools = vec![pool.clone()];
                    op.in_flight = in_flight.clone();
                    op.drain_within = drain_within.clone();
                    op.verb = Some(call);
                    ops.insert((pool.clone(), verb.clone()), op);
                }
                _ => {
                    replaced.insert(pool.clone());
                    flags.push(format!("unit-replacement-for:{pool}"));
                }
            }
        }
    }
    (ops.into_values().collect(), replaced)
}

/// The target's pools whose observed units are kept across the change: a
/// pool some running revision has too, that no class-U or -T change and no
/// replaced unit of the diff touches, and whose verb has a call.
fn kept_pools(input: &PlanInput, ctx: &Context, replaced: &BTreeSet<String>) -> BTreeSet<String> {
    let mut touched: BTreeSet<String> = replaced.clone();
    for c in input.diff.changes.iter().filter(|c| matches!(c.class, Class::U | Class::T)) {
        touched.extend(c.pools.iter().cloned());
    }
    for u in input.diff.units.iter().filter(|u| matches!(u.action, UnitAction::Replace | UnitAction::Retire)) {
        touched.insert(u.pool.clone());
    }
    let target = ctx.revisions.get(&ctx.target).cloned().unwrap_or_default();
    target
        .pools
        .keys()
        .filter(|p| !touched.contains(*p))
        .filter(|p| ctx.revisions.iter().any(|(label, r)| !ctx.is_target(label) && r.pools.contains_key(*p)))
        .cloned()
        .collect()
}

/// Instances at another revision in a pool that is not kept: what the change
/// takes away.
fn old_instances(ctx: &Context, state: &State) -> Vec<Instance> {
    state
        .instances
        .iter()
        .filter(|i| !ctx.is_target(&i.revision) && !ctx.kept.contains(&i.pool))
        .cloned()
        .collect()
}

/// Drained instances in a pool that is not kept, of any revision: devices
/// already taken out of service (by an earlier plan, or one superseded or
/// stopped after its drain), which a rebuild takes over before anything more
/// is drained. Nothing resumes them.
fn reclaimable(ctx: &Context, state: &State) -> Vec<Instance> {
    state.instances.iter().filter(|i| i.drained && !ctx.kept.contains(&i.pool)).cloned().collect()
}

/// What the change takes away at the end: every old instance, and every
/// drained one (a rollback's restored revision may have some).
fn leftovers(ctx: &Context, state: &State) -> Vec<Instance> {
    let mut out = old_instances(ctx, state);
    for i in reclaimable(ctx, state) {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

/// Each target pool's floor less its units: ready target units, and a kept
/// pool's units whatever their label.
fn deficits(ctx: &Context, state: &State) -> BTreeMap<String, i64> {
    let target = ctx.revisions.get(&ctx.target).cloned().unwrap_or_default();
    target
        .floors
        .iter()
        .map(|(pool, floor)| {
            let have = state
                .instances
                .iter()
                .filter(|i| &i.pool == pool && !i.drained && (ctx.is_target(&i.revision) || ctx.kept.contains(pool)))
                .count() as i64;
            (pool.clone(), (floor - have).max(0))
        })
        .filter(|(_, d)| *d > 0)
        .collect()
}

/// The target's unit of `pool`: its id, and the class and devices its
/// instance `n` takes.
fn unit_of(ctx: &Context, pool: &str, n: u32) -> Option<(String, String, i64)> {
    let id = ctx.target_units.get(pool)?;
    ctx.shape(id, &ctx.target).map(|s| {
        let (class, devices) = s.takes(n);
        (id.clone(), class, devices)
    })
}

/// The number the next instance of `pool`'s target unit has, `more` after
/// those there are.
fn next_n(ctx: &Context, state: &State, pool: &str, revision: &str, more: u32) -> u32 {
    ctx.target_units.get(pool).map_or(0, |unit| state.last_n(unit, revision)) + 1 + more
}

/// Devices the target needs that are not running, per class.
fn need_of(ctx: &Context, state: &State) -> BTreeMap<String, u64> {
    let mut need: BTreeMap<String, u64> = BTreeMap::new();
    for (pool, d) in deficits(ctx, state) {
        for more in 0..d as u32 {
            if let Some((_, class, devices)) = unit_of(ctx, &pool, next_n(ctx, state, &pool, &ctx.target, more)) {
                *need.entry(class).or_insert(0) += devices.max(0) as u64;
            }
        }
    }
    need
}

fn need_words(need: &BTreeMap<String, u64>) -> String {
    if need.is_empty() {
        return "no device more".to_string();
    }
    let parts: Vec<String> = need.iter().map(|(c, n)| format!("{n} more {c} device(s)")).collect();
    format!("the new pools need {}", parts.join(" and "))
}

/// The capacity fact a refusal names: free devices per class.
fn capacity_fact(start: &State, need: &BTreeMap<String, u64>) -> String {
    let mut classes: BTreeSet<&String> = start.free.keys().collect();
    classes.extend(need.keys());
    let parts: Vec<String> = classes
        .into_iter()
        .map(|c| {
            let free = start.free.get(c).copied().unwrap_or(0).max(0);
            match start.total.get(c) {
                Some(t) => format!("{c} {free} of {t}"),
                None => format!("{c} {free} (no total observed)"),
            }
        })
        .collect();
    format!("the free devices are {}", parts.join(", "))
}

/// An op of kind `kind` at revision `revision`, every other field empty.
pub fn blank(kind: OpKind, revision: &str) -> PlanOp {
    PlanOp {
        id: String::new(),
        op: kind,
        class: None,
        pools: Vec::new(),
        units: Vec::new(),
        revision: revision.to_string(),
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
        replicas: Default::default(),
    }
}

/// What every op of one plan is built from.
struct Builder<'a> {
    input: &'a PlanInput<'a>,
    ctx: &'a Context,
    s: &'a Settings,
    generation: u64,
    short: &'a str,
    /// `(need, dark)` when the plan carries a gate op.
    gate: Option<(GateNeed, bool)>,
    verbs: Vec<PlanOp>,
    /// Build object → the unit ids applying it restarts.
    render_units: BTreeMap<String, BTreeSet<String>>,
}

impl Builder<'_> {
    fn op(&self, kind: OpKind, revision: &str) -> PlanOp {
        let mut op = blank(kind, revision);
        op.fence = Some(self.generation);
        if let Some(f) = &self.s.finish_within {
            op.checks.push(format!("finish-within({f})"));
        }
        op
    }

    fn reserve(&self, units: &[String]) -> PlanOp {
        let mut op = self.op(OpKind::Reserve, self.short);
        op.units = units.to_vec();
        op.pools = pools_of(self.ctx, units);
        op
    }

    fn build(&self, kind: OpKind, units: &[String], disturbs: &[String]) -> PlanOp {
        let mut op = self.op(kind, self.short);
        op.class = Some(Class::U);
        op.units = units.to_vec();
        op.pools = pools_of(self.ctx, units);
        op.disturbs = disturbs.to_vec();
        op.objects = objects_in(self.input.renders, Phase::Build);
        op
    }

    fn verify(&self, pools: Vec<String>) -> PlanOp {
        let mut op = self.op(OpKind::Verify, self.short);
        op.pools = pools;
        let mut objects: BTreeSet<String> = objects_in(self.input.renders, Phase::Build).into_iter().collect();
        objects.extend(objects_in(self.input.renders, Phase::Verify));
        op.objects = objects.into_iter().collect();
        let mut checks = vec!["units-ready".to_string(), "routed-request".to_string()];
        if self.input.target.edges.iter().any(|e| e.family == "cut" && e.walked == Some(true)) {
            checks.push("hand-off-kv".to_string());
        }
        if renders_a_gateway(self.input.renders) {
            checks.push("gateway-acks".to_string());
        }
        checks.append(&mut op.checks);
        op.checks = checks;
        op
    }

    fn gate(&self, need: GateNeed, dark: bool) -> PlanOp {
        let mut op = self.op(OpKind::Gate, self.short);
        op.gate = Some(need);
        op.dark = dark;
        op.pools = self.ctx.revisions.get(self.short).map(|r| r.pools.keys().cloned().collect()).unwrap_or_default();
        op.checks.insert(0, format!("verdict({})", self.input.gate.verdict.word()));
        op
    }

    fn shift(&self, steps: Vec<f64>, holds: bool) -> PlanOp {
        let mut op = self.op(OpKind::ShiftSplit, self.short);
        op.class = Some(Class::R);
        op.steps = steps;
        op.objects = objects_in(self.input.renders, Phase::Shift);
        op.pools = self.ctx.revisions.get(self.short).map(|r| r.pools.keys().cloned().collect()).unwrap_or_default();
        op.checks.insert(0, "counts-sized-by-share".to_string());
        if holds {
            op.holds_if = self.s.holds_if.clone();
            op.at_least_samples = self.s.at_least_samples;
            op.when_unknown = Some(self.s.when_unknown);
        }
        op
    }

    fn drain(&self, units: &[Instance]) -> PlanOp {
        let revision = units.first().map(|i| i.revision.clone()).unwrap_or_default();
        let mut op = self.op(OpKind::Drain, &revision);
        op.class = Some(Class::E);
        op.units = units.iter().map(Instance::id).collect();
        op.pools = units.iter().map(|i| i.pool.clone()).collect::<BTreeSet<_>>().into_iter().collect();
        let drain = self.input.target.changes.iter().find(|c| c.does == "drain");
        op.in_flight = Some(drain.and_then(|c| c.in_flight.clone()).unwrap_or_else(|| "drain".to_string()));
        op.drain_within = drain.and_then(|c| c.drain_within.clone()).or_else(|| self.s.sessions_up_to.clone());
        op
    }

    /// One retire op per old revision, waiting for pinned sessions by the
    /// `sessions` policy; drained instances of a revision that counts as the
    /// target (a rollback's) are retired by an op of their own, which waits
    /// for no session (they serve none).
    fn retire(&self, old: &[Instance], shifted_with_holds: bool) -> Vec<PlanOp> {
        let keep = super::keep::after_last_shift(self.s, &self.input.observed.metrics, shifted_with_holds);
        let mut by: BTreeMap<(bool, String), Vec<String>> = BTreeMap::new();
        for i in old {
            let drained_target = i.drained && self.ctx.is_target(&i.revision);
            by.entry((drained_target, i.revision.clone())).or_default().push(i.id());
        }
        by.into_iter()
            .map(|((drained_target, revision), units)| {
                let mut op = self.op(OpKind::Retire, &revision);
                op.class = Some(Class::U);
                op.pools = pools_of(self.ctx, &units);
                op.units = units;
                if drained_target {
                    op.in_flight = Some("drained".to_string());
                } else {
                    op.in_flight = Some(self.s.sessions_then.clone());
                    op.drain_within = self.s.sessions_up_to.clone().or_else(|| self.s.finish_within.clone());
                    op.checks.insert(0, "sessions-ended".to_string());
                    // The previous revision is kept `keeps-previous-for`
                    // after the last shift, so going back is quick.
                    if let Some(rest) = keep {
                        op.checks.insert(1, format!("{}({})", super::keep::KEEP_PREVIOUS, super::keep::written(rest)));
                    }
                }
                op
            })
            .collect()
    }

    fn release(&self) -> PlanOp {
        self.op(OpKind::Release, self.short)
    }

    /// New target units to build for the deficits, within `avail` devices per
    /// class, numbered after those `state` has; the pool furthest below its
    /// floor first, ties by name.
    fn choose(&self, state: &State, avail: &mut BTreeMap<String, i64>, at_most: Option<usize>) -> Vec<String> {
        let mut deficit = deficits(self.ctx, state);
        let floors = self.ctx.revisions.get(&self.ctx.target).map(|r| r.floors.clone()).unwrap_or_default();
        let mut taken: BTreeMap<String, u32> = BTreeMap::new();
        let mut out = Vec::new();
        loop {
            if at_most.is_some_and(|n| out.len() >= n) {
                break;
            }
            let mut best: Option<(f64, String, String, String, i64, u32)> = None;
            for (pool, d) in &deficit {
                if *d <= 0 {
                    continue;
                }
                let more = self.ctx.target_units.get(pool).and_then(|u| taken.get(u)).copied().unwrap_or(0);
                let n = next_n(self.ctx, state, pool, self.short, more);
                let Some((unit, class, devices)) = unit_of(self.ctx, pool, n) else {
                    continue;
                };
                if avail.get(&class).copied().unwrap_or(0) < devices {
                    continue;
                }
                let floor = floors.get(pool).copied().unwrap_or(1).max(1) as f64;
                let weight = *d as f64 / floor;
                if best.as_ref().is_none_or(|b| weight > b.0 + 1e-12) {
                    best = Some((weight, pool.clone(), unit, class, devices, n));
                }
            }
            let Some((_, pool, unit, class, devices, n)) = best else {
                break;
            };
            *taken.entry(unit.clone()).or_insert(0) += 1;
            out.push(instance_id(&unit, self.short, n));
            *avail.entry(class).or_insert(0) -= devices;
            if let Some(d) = deficit.get_mut(&pool) {
                *d -= 1;
            }
        }
        out
    }

    /// The ramp steps still ahead of a target sent `share` already.
    fn ramp_ahead(&self, share: f64) -> Vec<f64> {
        let mut steps: Vec<f64> = self.s.ramp.iter().copied().filter(|x| *x > share + 1e-12).collect();
        if steps.last().is_none_or(|x| *x < 1.0) {
            steps.push(1.0);
        }
        steps
    }

    /// The verb ops, then a verify of the pools they act on.
    fn push_verbs(&self, ops: &mut Vec<PlanOp>, state: &mut State) -> Result<(), Vec<String>> {
        for v in &self.verbs {
            step(self, ops, v.clone(), state)?;
        }
        if !self.verbs.is_empty() {
            let pools: BTreeSet<String> = self.verbs.iter().flat_map(|v| v.pools.iter().cloned()).collect();
            step(self, ops, self.verify(pools.into_iter().collect()), state)?;
        }
        Ok(())
    }

    /// The instances of another revision the objects `op` applies restart
    /// (the render's `disturbs`; a pool kept across is applied over in
    /// place), added to its `disturbs`.
    fn fold_disturbs(&self, op: &mut PlanOp, state: &State) {
        let units: BTreeSet<&String> = op.objects.iter().filter_map(|o| self.render_units.get(o)).flatten().collect();
        for i in &state.instances {
            if units.contains(&i.unit) && !self.ctx.is_target(&i.revision) && !self.ctx.kept.contains(&i.pool) && !op.disturbs.contains(&i.id()) {
                op.disturbs.push(i.id());
            }
        }
    }

    /// The rest of the ramp, from the share sent now to all of it: with a
    /// gate that is not dark still to run, the canary step first, then the
    /// gate (a measurement on the canary share) and the verbs it guards,
    /// then the rest.
    fn shift_rest(&self, ops: &mut Vec<PlanOp>, state: &mut State, gated: &mut bool) -> Result<(), Vec<String>> {
        let ramp = self.ramp_ahead(state.target_share(self.ctx));
        match self.gate {
            Some((need, false)) if !*gated => {
                *gated = true;
                if ramp.len() > 1 {
                    step(self, ops, self.shift(vec![ramp[0]], false), state)?;
                    step(self, ops, self.gate(need, false), state)?;
                    self.push_verbs(ops, state)?;
                    step(self, ops, self.shift(ramp[1..].to_vec(), true), state)
                } else {
                    step(self, ops, self.gate(need, false), state)?;
                    self.push_verbs(ops, state)?;
                    step(self, ops, self.shift(ramp, true), state)
                }
            }
            _ if ramp.len() > 1 => {
                step(self, ops, self.shift(vec![ramp[0]], false), state)?;
                step(self, ops, self.shift(ramp[1..].to_vec(), true), state)
            }
            _ => step(self, ops, self.shift(ramp, true), state),
        }
    }

    /// The ramp's steps the capacity built so far can carry: each step not
    /// above the target's share of the serving units (never all of it while
    /// old units serve). With a gate that is not dark still to run, only the
    /// canary step, then the gate; nothing when the canary is above what
    /// the capacity carries.
    fn shift_by_capacity(&self, ops: &mut Vec<PlanOp>, state: &mut State, gated: &mut bool) -> Result<(), Vec<String>> {
        let ctx = self.ctx;
        let target = state.instances.iter().filter(|i| i.serving() && ctx.is_target(&i.revision)).count();
        let rest = state
            .instances
            .iter()
            .filter(|i| i.serving() && !ctx.is_target(&i.revision) && !ctx.kept.contains(&i.pool))
            .count();
        let cap = if target + rest == 0 { 1.0 } else { target as f64 / (target + rest) as f64 };
        let carried = |x: f64| x <= cap + 1e-12 && x < 1.0 - 1e-12;
        if !*gated && let Some((need, false)) = self.gate {
            let Some(canary) = self.ramp_ahead(state.target_share(ctx)).first().copied().filter(|x| carried(*x)) else {
                return Ok(());
            };
            step(self, ops, self.shift(vec![canary], false), state)?;
            step(self, ops, self.gate(need, false), state)?;
            *gated = true;
            self.push_verbs(ops, state)?;
        }
        let steps: Vec<f64> = self.ramp_ahead(state.target_share(ctx)).into_iter().filter(|x| carried(*x)).collect();
        if !steps.is_empty() {
            step(self, ops, self.shift(steps, true), state)?;
        }
        Ok(())
    }

    /// A surge: build beside, verify, gate, shift, retire, release. Every op
    /// is simulated as it is written.
    fn surge(&self, start: &State) -> Result<Vec<PlanOp>, Vec<String>> {
        let ctx = self.ctx;
        let mut state = start.clone();
        let mut ops: Vec<PlanOp> = Vec::new();
        let mut avail: BTreeMap<String, i64> = start.free.clone();
        let build = self.choose(start, &mut avail, None);
        step(self, &mut ops, self.reserve(&build), &mut state)?;
        if self.gate.is_none() {
            for v in &self.verbs {
                step(self, &mut ops, v.clone(), &mut state)?;
            }
        }
        // A rollback re-applies the restored revision's stored render, even
        // where its units still run.
        let restoring = ctx.equivalent.len() > 1;
        let built_pools = if restoring {
            ctx.revisions.get(self.short).map(|r| r.pools.keys().cloned().collect()).unwrap_or_default()
        } else {
            pools_of(ctx, &build)
        };
        if !build.is_empty() || restoring {
            let mut op = self.build(OpKind::BuildPool, &build, &[]);
            op.pools = built_pools.clone();
            step(self, &mut ops, op, &mut state)?;
        }
        if !build.is_empty() || restoring || (self.gate.is_none() && !self.verbs.is_empty()) {
            step(self, &mut ops, self.verify(built_pools), &mut state)?;
        }
        let mut gated = self.gate.is_none();
        if let Some((need, true)) = self.gate {
            step(self, &mut ops, self.gate(need, true), &mut state)?;
            gated = true;
            self.push_verbs(&mut ops, &mut state)?;
        }
        if state.target_share(ctx) < 1.0 - 1e-12 {
            self.shift_rest(&mut ops, &mut state, &mut gated)?;
        } else if !gated && let Some((need, false)) = self.gate {
            step(self, &mut ops, self.gate(need, false), &mut state)?;
            self.push_verbs(&mut ops, &mut state)?;
        }
        for op in self.retire(&leftovers(ctx, &state), shifted_with_holds(&ops)) {
            step(self, &mut ops, op, &mut state)?;
        }
        step(self, &mut ops, self.release(), &mut state)?;
        floors_met(ctx, &state)?;
        Ok(chain(ops))
    }
}

/// Whether the plan's last shift watches its holds: its last step's time
/// floor counts toward `keeps-previous-for` ([`super::keep`]).
fn shifted_with_holds(ops: &[PlanOp]) -> bool {
    ops.iter().rev().find(|o| o.op == OpKind::ShiftSplit).is_some_and(|o| !o.holds_if.is_empty())
}

/// Every floor of the target is met once the plan has run: else the
/// `at-least(role:<pool>, <n>)` it falls short of.
fn floors_met(ctx: &Context, state: &State) -> Result<(), Vec<String>> {
    let floors = ctx.revisions.get(&ctx.target).map(|r| r.floors.clone()).unwrap_or_default();
    let short: Vec<String> = deficits(ctx, state)
        .keys()
        .map(|p| format!("at-least(role:{p}, {})", floors.get(p).copied().unwrap_or(1)))
        .collect();
    if short.is_empty() { Ok(()) } else { Err(short) }
}

fn pools_of(ctx: &Context, units: &[String]) -> Vec<String> {
    units
        .iter()
        .filter_map(|u| simulate::parse_instance(u))
        .filter_map(|(unit, _, _)| ctx.shapes.get(&unit).map(|s| s.pool.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Each op after the one before it, numbered `o1…` (docs/102 §8.3).
fn chain(ops: Vec<PlanOp>) -> Vec<PlanOp> {
    let after: Vec<Vec<usize>> = (0..ops.len()).map(|i| if i == 0 { Vec::new() } else { vec![i - 1] }).collect();
    dag::number(ops, &after)
}

/// The largest `k` whose interleaved plan keeps every invariant at every step;
/// the invariants the smallest breaks when none does.
fn interleaved(b: &Builder, start: &State, fits: bool) -> Result<(Vec<PlanOp>, Option<u64>), Vec<String>> {
    let old = old_instances(b.ctx, start).len();
    if old == 0 {
        // Nothing to free: the new units fit in what is free, or no plan
        // keeps the floors.
        if !fits {
            let mut broken: Vec<String> = need_of(b.ctx, start).keys().map(|c| format!("devices-within({c})")).collect();
            broken.sort();
            return Err(broken);
        }
        return b.surge(start).map(|ops| (ops, None));
    }
    let mut first_broken = Vec::new();
    for k in (1..=old).rev() {
        match interleave(b, start, k) {
            Ok(ops) => return Ok((ops, Some(k as u64))),
            Err(broken) => first_broken = broken,
        }
    }
    Err(first_broken)
}

/// Push `op`, apply it to `state`, and say which invariants it broke. A
/// build folds in what its objects restart first, and a build or verify
/// says how many target instances each of its pools has once applied.
fn step(b: &Builder, ops: &mut Vec<PlanOp>, mut op: PlanOp, state: &mut State) -> Result<(), Vec<String>> {
    let ctx = b.ctx;
    if matches!(op.op, OpKind::BuildPool | OpKind::Rebuild) {
        b.fold_disturbs(&mut op, state);
    }
    if op.op == OpKind::ShiftSplit {
        for s in 0..op.steps.len() {
            simulate::apply(&op, state, ctx, Some(s));
            let broken = simulate::check(state, ctx);
            if !broken.is_empty() {
                return Err(broken);
            }
        }
    } else {
        simulate::apply(&op, state, ctx, None);
        let broken = simulate::check(state, ctx);
        if !broken.is_empty() {
            return Err(broken);
        }
    }
    if matches!(op.op, OpKind::BuildPool | OpKind::Rebuild | OpKind::Verify) {
        op.replicas = op
            .pools
            .iter()
            .map(|p| {
                let n = state.instances.iter().filter(|i| &i.pool == p && !i.drained && ctx.is_target(&i.revision)).count();
                (p.clone(), n as u64)
            })
            .collect();
    }
    ops.push(op);
    Ok(())
}

/// The old instances to drain next, `k` of them, chosen one at a time: a
/// unit of a revision no traffic is sent to first, then one of the pool with
/// the most serving units, never one whose drain breaks an invariant while
/// another does not (ties by revision, unit, and the last-numbered first).
fn next_old(ctx: &Context, state: &State, k: usize) -> Vec<Instance> {
    // Instances of one unit at one revision, both ready or both not, are
    // alike: the last-numbered of each such group stands for it, so a pick
    // weighs a handful of groups however many instances there are. Draining
    // changes no share, so which revisions are served stays the same.
    let mut trial = state.clone();
    let mut out: Vec<Instance> = Vec::new();
    let serving = trial.serving_revisions();
    let mut groups: BTreeMap<(String, String, bool), Vec<Instance>> = BTreeMap::new();
    for i in old_instances(ctx, &trial).into_iter().filter(|i| !i.drained) {
        groups.entry((i.revision.clone(), i.unit.clone(), i.ready)).or_default().push(i);
    }
    let mut running: BTreeMap<(String, String), usize> = BTreeMap::new();
    for i in trial.instances.iter().filter(|i| i.serving()) {
        *running.entry((i.revision.clone(), i.pool.clone())).or_default() += 1;
    }
    for g in groups.values_mut() {
        g.sort_by_key(|i| i.n);
    }
    while out.len() < k {
        let mut candidates: Vec<Instance> = groups.values().filter_map(|g| g.last().cloned()).collect();
        if candidates.is_empty() {
            break;
        }
        let redundancy = |i: &Instance| running.get(&(i.revision.clone(), i.pool.clone())).copied().unwrap_or(0);
        candidates.sort_by(|a, b| {
            (serving.contains(&a.revision), std::cmp::Reverse(redundancy(a)), &a.revision, &a.unit, std::cmp::Reverse(a.n)).cmp(&(
                serving.contains(&b.revision),
                std::cmp::Reverse(redundancy(b)),
                &b.revision,
                &b.unit,
                std::cmp::Reverse(b.n),
            ))
        });
        let before = simulate::check(&trial, ctx);
        let find = |s: &State, i: &Instance| s.instances.iter().position(|x| x.unit == i.unit && x.revision == i.revision && x.n == i.n);
        let mut keeps = |i: &Instance| {
            let Some(at) = find(&trial, i) else { return false };
            trial.instances[at].drained = true;
            let kept = simulate::check(&trial, ctx).len() <= before.len();
            trial.instances[at].drained = false;
            kept
        };
        let pick = candidates.iter().find(|i| keeps(i)).unwrap_or(&candidates[0]).clone();
        if let Some(at) = find(&trial, &pick) {
            trial.instances[at].drained = true;
        }
        if pick.serving()
            && let Some(n) = running.get_mut(&(pick.revision.clone(), pick.pool.clone()))
        {
            *n -= 1;
        }
        if let Some(g) = groups.get_mut(&(pick.revision.clone(), pick.unit.clone(), pick.ready)) {
            g.pop();
        }
        out.push(pick);
    }
    out
}

/// Devices `units` take, per class, each by its own revision's shape.
fn devices(ctx: &Context, units: &[Instance]) -> BTreeMap<String, i64> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for i in units {
        let (class, n) = simulate::devices_of(ctx, &i.unit, &i.revision, i.n);
        *out.entry(class).or_insert(0) += n;
    }
    out
}

fn devices_of_ids(ctx: &Context, ids: &[String]) -> BTreeMap<String, i64> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for id in ids {
        if let Some((unit, revision, n)) = simulate::parse_instance(id) {
            let (class, n) = simulate::devices_of(ctx, &unit, &revision, n);
            *out.entry(class).or_insert(0) += n;
        }
    }
    out
}

fn add_all(a: &mut BTreeMap<String, i64>, b: &BTreeMap<String, i64>) {
    for (k, v) in b {
        *a.entry(k.clone()).or_insert(0) += v;
    }
}

/// Whether every pool of the target has a serving target unit.
fn target_whole(ctx: &Context, state: &State) -> bool {
    ctx.revisions
        .get(&ctx.target)
        .is_some_and(|r| r.pools.keys().all(|p| state.serving_for(ctx, &ctx.target, p) > 0))
}

/// One interleaved plan, `k` old units at a time. Units already drained
/// (by a plan stopped or superseded after its drain) are taken over first,
/// before anything more is drained: they count among the `k`.
fn interleave(b: &Builder, start: &State, k: usize) -> Result<Vec<PlanOp>, Vec<String>> {
    let ctx = b.ctx;
    let mut state = start.clone();
    let mut ops: Vec<PlanOp> = Vec::new();
    let mut gated = b.gate.is_none();

    // A dark gate runs before any shift: with no room beside the old pools,
    // on a reduced dark unit — one unit of each new pool — made from free
    // devices, drained units, or units drained for it.
    let mut dark_from_free = Vec::new();
    let mut dark_taken: Vec<Instance> = Vec::new();
    let mut dark_drain: Vec<Instance> = Vec::new();
    let mut dark_units: Vec<String> = Vec::new();
    if let Some((_, true)) = b.gate {
        let mut free = state.free.clone();
        let one_each: Vec<String> = deficits(ctx, &state)
            .keys()
            .filter(|p| state.serving_for(ctx, &ctx.target, p) == 0)
            .filter_map(|p| ctx.target_units.get(p))
            .map(|unit| instance_id(unit, b.short, state.last_n(unit, b.short) + 1))
            .collect();
        let need = devices_of_ids(ctx, &one_each);
        let covered = |free: &BTreeMap<String, i64>| need.iter().all(|(c, n)| free.get(c).copied().unwrap_or(0) >= *n);
        if covered(&free) {
            dark_from_free = one_each.clone();
        } else {
            for i in reclaimable(ctx, &state) {
                if covered(&free) {
                    break;
                }
                add_all(&mut free, &devices(ctx, std::slice::from_ref(&i)));
                dark_taken.push(i);
            }
            let old = next_old(ctx, &state, old_instances(ctx, &state).len());
            let mut d = 0;
            while !covered(&free) && d < old.len() {
                add_all(&mut free, &devices(ctx, &old[d..=d]));
                d += 1;
            }
            if !covered(&free) {
                let mut broken: Vec<String> = need.keys().map(|c| format!("devices-within({c})")).collect();
                broken.sort();
                return Err(broken);
            }
            dark_drain = old[..d].to_vec();
        }
        dark_units = one_each;
    }

    // The reserve holds, from the first step, the devices of every unit a
    // rebuild of this plan takes over (docs/102 §8.4): those drained for the
    // dark unit now, and those of each later step as it is planned.
    let mut reserve = b.reserve(&dark_from_free);
    reserve.hold_devices(dark_taken.iter().chain(dark_drain.iter()).map(Instance::id));
    step(b, &mut ops, reserve, &mut state)?;
    if gated {
        for v in &b.verbs {
            step(b, &mut ops, v.clone(), &mut state)?;
        }
    }
    if !dark_units.is_empty() {
        if dark_drain.is_empty() && dark_taken.is_empty() {
            step(b, &mut ops, b.build(OpKind::BuildPool, &dark_units, &[]), &mut state)?;
        } else {
            if !dark_drain.is_empty() {
                step(b, &mut ops, b.drain(&dark_drain), &mut state)?;
            }
            let disturbs: Vec<String> = dark_taken.iter().chain(dark_drain.iter()).map(Instance::id).collect();
            step(b, &mut ops, b.build(OpKind::Rebuild, &dark_units, &disturbs), &mut state)?;
        }
        step(b, &mut ops, b.verify(pools_of(ctx, &dark_units)), &mut state)?;
    }
    if let Some((need, true)) = b.gate {
        step(b, &mut ops, b.gate(need, true), &mut state)?;
        gated = true;
        b.push_verbs(&mut ops, &mut state)?;
    }

    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 4096 {
            return Err(vec!["a plan that never ends".to_string()]);
        }
        if !deficits(ctx, &state).is_empty() {
            let taken = reclaimable(ctx, &state);
            let old = next_old(ctx, &state, k.saturating_sub(taken.len()));
            // Held from the first step: the reserve (the plan's first op)
            // names them, and from now on they are the plan's.
            let held: Vec<String> = taken.iter().chain(old.iter()).map(Instance::id).collect();
            if let Some(reserve) = ops.first_mut().filter(|o| o.op == OpKind::Reserve) {
                reserve.hold_devices(held.iter().cloned());
                state.holding.extend(held);
            }
            let mut avail = state.free.clone();
            add_all(&mut avail, &state.held);
            add_all(&mut avail, &devices(ctx, &taken));
            if !old.is_empty() {
                step(b, &mut ops, b.drain(&old), &mut state)?;
                add_all(&mut avail, &devices(ctx, &old));
            }
            let built = b.choose(&state, &mut avail, None);
            if built.is_empty() && old.is_empty() && taken.is_empty() {
                let mut broken: Vec<String> = need_of(ctx, &state).keys().map(|c| format!("devices-within({c})")).collect();
                broken.sort();
                return Err(broken);
            }
            let disturbs: Vec<String> = taken.iter().chain(old.iter()).map(Instance::id).collect();
            if !built.is_empty() || !disturbs.is_empty() {
                step(b, &mut ops, b.build(OpKind::Rebuild, &built, &disturbs), &mut state)?;
            }
            if !built.is_empty() {
                step(b, &mut ops, b.verify(pools_of(ctx, &built)), &mut state)?;
            }
            if target_whole(ctx, &state) {
                b.shift_by_capacity(&mut ops, &mut state, &mut gated)?;
            }
            continue;
        }
        // Every floor is met: move the rest of the traffic along the ramp
        // and retire what is left.
        if state.target_share(ctx) < 1.0 - 1e-12 {
            b.shift_rest(&mut ops, &mut state, &mut gated)?;
        } else if !gated && let Some((need, false)) = b.gate {
            step(b, &mut ops, b.gate(need, false), &mut state)?;
            gated = true;
            b.push_verbs(&mut ops, &mut state)?;
        }
        for op in b.retire(&leftovers(ctx, &state), shifted_with_holds(&ops)) {
            step(b, &mut ops, op, &mut state)?;
        }
        break;
    }
    let _ = gated;
    step(b, &mut ops, b.release(), &mut state)?;
    floors_met(ctx, &state)?;
    Ok(chain(ops))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_threshold_reads_as_a_share_a_length_or_a_number() {
        assert_eq!(threshold("1%"), Some(0.01));
        assert_eq!(threshold("500ms"), Some(0.5));
        assert_eq!(threshold("2"), Some(2.0));
        assert_eq!(threshold("soon"), None);
    }

    /// Mutation, measured: reading `kept: yes` as `Kept` when the deployment
    /// promises the word fails the second assertion.
    #[test]
    fn the_revision_settings_read_off_the_fields_table() {
        let fields: BTreeMap<String, Value> = [
            ("revision.ramp", serde_json::json!([0.1, 1])),
            ("revision.holds-if.error-rate.statistic", serde_json::json!("share")),
            ("revision.holds-if.error-rate.less-than", serde_json::json!("1%")),
            ("revision.holds-if.first-reply-within.statistic", serde_json::json!("percentile")),
            ("revision.holds-if.first-reply-within.kept", serde_json::json!("yes")),
            ("promises.first-reply-within", serde_json::json!("1s")),
            ("revision.sessions.then", serde_json::json!("end")),
            ("revision.on-stall", serde_json::json!("restore-previous")),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let s = settings_of(&fields);
        assert_eq!(s.ramp, vec![0.1, 1.0]);
        assert_eq!(s.holds_if[1].comparator, Comparator::LessThan(1.0));
        assert_eq!(s.holds_if[0].comparator, Comparator::LessThan(0.01));
        assert_eq!(s.sessions_then, "end");
        assert_eq!(s.on_stall, OnStall::RestorePrevious);
        assert_eq!(s.when_superseded, "at-next-op");
    }
}
