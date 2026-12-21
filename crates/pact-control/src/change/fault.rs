//! **The fault lane** (docs/102 §8.7 rule 10, §10; §15 test 20).
//!
//! A failed unit is replaced at the revision and fingerprint it was running
//! — never at head, never on another device class, platform or build: those
//! are revisions, through the whole of docs/102 §8. The fault lane only
//! puts back what was there, from the unit's own stored compile output.
//!
//! | Fault | Ops |
//! |---|---|
//! | a crash (`fails-as: unit`) | one `rebuild` of the unit at its own revision ([`replace`]) |
//! | hung but alive | `drain` it unroutable, in-flight work aborted, then `rebuild` ([`hung`]) |
//! | a pre-emption notice | `drain` within the notice — in-flight work migrated by replay to the pool's other ready units, or aborted when there are none — then `rebuild` on-demand ([`preempted`]) |
//!
//! Every op is class U, at the fault priority (`fencing.priority` first),
//! under the fence's generation, and its `checks` name what the replacement
//! must match: revision, device class, platform, build and state
//! fingerprints.
//!
//! Owner: slice S6.

// A refusal is data, returned as the plan's signatures say (`Result<_,
// Refusal>`, as `agent::realise` does): boxing it would make every caller
// unbox the one type a plan and a render say "no" with.
#![allow(clippy::result_large_err)]

use pact_loader::serving::resolved::ObservedUnit;
use serde_json::Value;

use super::diff::View;
use super::{Class, OpKind, PlanOp};
use crate::Refusal;
use crate::observed::Observed;

/// A unit that cannot be replaced at its own revision.
pub const WITHOUT_REVISION: &str = "serving/a-fault-replacement-without-its-revision";
/// A replacement asked for on another device class, platform or build.
pub const ACROSS: &str = "serving/a-fault-replacement-across-classes";
/// A pre-emption notice that is no length of time.
pub const NO_NOTICE: &str = "serving/a-pre-emption-notice-that-is-no-length";

/// What a replacement must match: its revision, and the stored revision's
/// device class, platform, build and state fingerprints for the pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint {
    pub revision: String,
    pub pool: String,
    pub device_class: Option<String>,
    pub platform: Option<String>,
    pub build: Option<String>,
    pub states: Vec<String>,
}

impl Fingerprint {
    fn checks(&self) -> Vec<String> {
        let mut out = vec![format!("revision={}", self.revision)];
        if let Some(c) = &self.device_class {
            out.push(format!("device-class={c}"));
        }
        if let Some(p) = &self.platform {
            out.push(format!("platform={p}"));
        }
        if let Some(b) = &self.build {
            out.push(format!("build={b}"));
        }
        out.extend(self.states.iter().map(|s| format!("state={s}")));
        out
    }
}

fn the_unit<'a>(unit: &str, observed: &'a Observed) -> Result<&'a ObservedUnit, Refusal> {
    observed.slice.units.iter().find(|u| u.unit == unit).ok_or_else(|| {
        Refusal::new(
            WITHOUT_REVISION,
            format!("no observed unit '{unit}' of '{}'", observed.deployment),
            "the unit, observed".to_string(),
            "nothing".to_string(),
            "Observe again; a unit no target reports cannot be replaced.",
        )
        .on(unit.to_string())
    })
}

/// What `unit` was running, read from its own stored revision.
pub fn fingerprint(unit: &str, observed: &Observed) -> Result<Fingerprint, Refusal> {
    let u = the_unit(unit, observed)?;
    let refuse = |why: String| {
        Refusal::new(
            WITHOUT_REVISION,
            format!("unit '{unit}' cannot be put back as it ran: {why}"),
            "its revision's stored compile output".to_string(),
            "none".to_string(),
            "Store the compile output of every revision a unit runs (`running:`); a fault is never replaced at another revision.",
        )
        .on(unit.to_string())
    };
    let Some(revision) = u.revision.clone() else {
        return Err(refuse("the target does not say which revision it runs".to_string()));
    };
    let Some(stored) = observed.running.iter().find(|s| s.short == revision).filter(|s| s.compiled.is_object()) else {
        return Err(refuse(format!("revision {revision} is not stored")));
    };
    let view = View::of(&stored.compiled);
    let pool = u
        .pool
        .clone()
        .or_else(|| view.pools.keys().find(|p| view.unit_of(p).as_deref() == Some(unit)).cloned())
        .ok_or_else(|| refuse(format!("no pool of revision {revision} has unit '{unit}'")))?;
    let key = view.pools.get(&pool).and_then(|p| p.get("engine")).and_then(|e| e.get("key")).cloned().unwrap_or(Value::Null);
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let platform = key
        .get("platform")
        .filter(|p| p.is_object())
        .map(|p| format!("{}@{}", text(p.get("name")).unwrap_or_default(), text(p.get("version")).unwrap_or_default()));
    let mut states: Vec<String> = view
        .works
        .iter()
        .filter(|w| w.get("pools").and_then(Value::as_array).is_some_and(|ps| ps.iter().any(|p| p.as_str() == Some(pool.as_str()))))
        .flat_map(|w| w.get("ports").and_then(Value::as_array).cloned().unwrap_or_default())
        .filter_map(|p| p.get("fingerprint").and_then(Value::as_str).map(str::to_string))
        .collect();
    states.sort();
    states.dedup();
    Ok(Fingerprint {
        revision,
        device_class: text(key.get("device-class")),
        platform,
        build: text(key.get("build")),
        states,
        pool,
    })
}

fn op(id: &str, kind: OpKind, f: &Fingerprint, unit: &str, observed: &Observed) -> PlanOp {
    PlanOp {
        id: id.to_string(),
        op: kind,
        class: Some(Class::U),
        pools: vec![f.pool.clone()],
        units: vec![unit.to_string()],
        revision: f.revision.clone(),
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
        disturbs: vec![unit.to_string()],
        fence: observed.fence.as_ref().map(|x| x.generation),
        verb: None,
        replicas: Default::default(),
    }
}

fn rebuild(id: &str, f: &Fingerprint, unit: &str, observed: &Observed) -> PlanOp {
    let mut o = op(id, OpKind::Rebuild, f, unit, observed);
    o.checks = f.checks();
    o
}

/// Replace crashed `unit` at its own revision and fingerprint: one `rebuild`.
pub fn replace(unit: &str, observed: &Observed) -> Result<PlanOp, Refusal> {
    let f = fingerprint(unit, observed)?;
    let mut o = rebuild("f1", &f, unit, observed);
    o.in_flight = Some("abort".to_string());
    Ok(o)
}

/// [`replace`], asked for on `device_class`: refused when it is not the one
/// the unit ran on — another device class is a revision.
pub fn replace_on(unit: &str, device_class: &str, observed: &Observed) -> Result<PlanOp, Refusal> {
    let f = fingerprint(unit, observed)?;
    if f.device_class.as_deref().is_some_and(|c| c != device_class) {
        return Err(Refusal::new(
            ACROSS,
            format!(
                "unit '{unit}' ran on device class '{}' at revision {}, and its replacement was asked for on '{device_class}'",
                f.device_class.clone().unwrap_or_default(),
                f.revision
            ),
            format!("device class '{}'", f.device_class.clone().unwrap_or_default()),
            device_class.to_string(),
            "Replace it where it ran; to move the pool to another device class, write a revision.",
        )
        .on(unit.to_string()));
    }
    replace(unit, observed)
}

/// A unit hung but alive: made unroutable (drained, its in-flight work
/// aborted, since it answers nothing), then rebuilt at its own revision.
pub fn hung(unit: &str, observed: &Observed) -> Result<Vec<PlanOp>, Refusal> {
    let f = fingerprint(unit, observed)?;
    let mut off = op("f1", OpKind::Drain, &f, unit, observed);
    off.in_flight = Some("abort".to_string());
    off.checks = vec!["unroutable".to_string()];
    let mut back = rebuild("f2", &f, unit, observed);
    back.after = vec!["f1".to_string()];
    Ok(vec![off, back])
}

/// A pre-emption notice of `notice` (`30s`) on `unit`: drained within the
/// notice — its in-flight work migrated by replay when the pool has another
/// ready unit, else aborted — then rebuilt on-demand at its own revision.
pub fn preempted(unit: &str, notice: &str, observed: &Observed) -> Result<Vec<PlanOp>, Refusal> {
    if crate::duration(notice).is_none() {
        return Err(Refusal::new(
            NO_NOTICE,
            format!("the pre-emption notice on '{unit}' says '{notice}', which is no length of time"),
            "a length of time (`30s`, `2m`)".to_string(),
            notice.to_string(),
            "Give the notice the provider gave, as a length of time.",
        )
        .on(unit.to_string()));
    }
    let f = fingerprint(unit, observed)?;
    let others = observed.slice.units.iter().any(|u| {
        u.unit != unit
            && !u.drained
            && u.pool.as_deref() == Some(f.pool.as_str())
            && u.ready.unwrap_or_else(|| u.replicas.unwrap_or(0)) > 0
    }) || observed
        .slice
        .units
        .iter()
        .find(|u| u.unit == unit)
        .is_some_and(|u| u.ready.unwrap_or(0) > 1 || u.replicas.unwrap_or(0) > 1);
    let mut off = op("f1", OpKind::Drain, &f, unit, observed);
    off.drain_within = Some(notice.trim().to_string());
    if others {
        off.in_flight = Some("migrate".to_string());
        off.checks = vec!["replay".to_string()];
    } else {
        off.in_flight = Some("abort".to_string());
    }
    let mut back = rebuild("f2", &f, unit, observed);
    back.after = vec!["f1".to_string()];
    Ok(vec![off, back])
}
