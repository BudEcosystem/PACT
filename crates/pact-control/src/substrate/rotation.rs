//! **Rotation before walltime** (docs/102 §6.7, §8.7 rule 10, §10's
//! walltime row): a substrate that ends every allocation at a walltime has each
//! unit replaced before then, **at the unit's own revision and fingerprint**,
//! never at head, with the old and the new serving together for the overlap.
//!
//! Everything here is read from data: the record's limits `max-walltime`
//! (the walltime in `pact`'s own words) and `rotate-before` (the overlap), the
//! record's objects, the observed state's units, capacity, splits and stored
//! revisions. A record with no `max-walltime` rotates nothing.
//!
//! One rotation is five ops, each after the one before:
//!
//! | Op | What it does |
//! |---|---|
//! | `reserve` | holds the devices the replacement needs for the overlap; with no capacity it waits at most until the old job's walltime, and that expiry is the `on-stall` trigger ([`ON_STALL`]) |
//! | `rotate` | submits the same render at the unit's own revision, its job named with the rotation count |
//! | `verify` | the replacement is ready, at that revision, running the engine key (fingerprint) that revision stored |
//! | `shift-split` | the endpoints file is rewritten with where the replacement landed; every split's share is kept as observed (a ramp is not moved) |
//! | `retire` | the old job is drained within the overlap and ends |
//!
//! When the observed state names no start for a unit, no rotation is
//! planned for it: a start is a fact the substrate reports, never a guess.

use std::collections::BTreeMap;
use std::time::Duration;

use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::resolved::json::canonical;
use pact_render::TargetRecord;
use serde_json::Value;

use super::Rotation;
use crate::Tick;
use crate::change::{Class, OpKind, PlanOp};
use crate::observed::Observed;

/// The record limit that says, in `pact`'s words, the longest an allocation
/// runs (docs/102 §6.7, a substrate's `max-walltime`).
pub const MAX_WALLTIME: &str = "max-walltime";

/// The record limit that says how long before the walltime a replacement
/// starts: the overlap.
pub const ROTATE_BEFORE: &str = "rotate-before";

/// The record object both text targets write their discovery file as: what
/// the shift rewrites. Every other object of the record is the unit's own.
pub const ENDPOINTS_OBJECT: &str = "endpoints";

/// The first word of the check a `reserve` op carries when the overlap has
/// no capacity now: the reservation waits, and its expiry at the old job's
/// walltime is the plan's `on-stall` trigger.
pub const ON_STALL: &str = "on-stall";

/// One unit's allocation as the substrate reports it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Job {
    /// The unit's id.
    pub unit: String,
    pub pool: Option<String>,
    /// The revision label it runs: what its replacement runs.
    pub revision: String,
    /// When its allocation started.
    pub started_at: Tick,
    /// How many times it was replaced before its walltime already: its own
    /// name carries that count, its replacement the next.
    pub rotations: u64,
    /// How many replicas (jobs) of the unit run at this revision.
    pub replicas: u64,
}

/// The jobs the observed state reports: every unit that is not drained and
/// names its revision and the tick its allocation started at
/// (`units[].started-at`; `units[].rotations` when it says one). Read from
/// the observed state as it is written ([`crate::observed::to_json`]), so a
/// field the file format gains is read without a second reader.
pub fn jobs(observed: &Observed) -> Vec<Job> {
    let v = crate::observed::to_json(observed);
    jobs_of(v.get("units").unwrap_or(&Value::Null))
}

/// [`jobs`], from the observed state's `units` as JSON.
pub fn jobs_of(units: &Value) -> Vec<Job> {
    let mut out: Vec<Job> = units
        .as_array()
        .into_iter()
        .flatten()
        .filter(|u| !u.get("drained").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|u| {
            Some(Job {
                unit: u.get("unit")?.as_str()?.to_string(),
                pool: u.get("pool").and_then(Value::as_str).map(str::to_string),
                revision: u.get("revision")?.as_str()?.to_string(),
                started_at: u.get("started-at")?.as_u64()?,
                rotations: u.get("rotations").and_then(Value::as_u64).unwrap_or(0),
                replicas: u.get("replicas").and_then(Value::as_u64).unwrap_or(1).max(1),
            })
        })
        .collect();
    out.sort();
    out
}

/// A limit of `record` read as a length of time.
fn limit(record: &TargetRecord, name: &str) -> Option<Duration> {
    record.limit(name).and_then(|l| l.value.as_deref()).and_then(crate::duration)
}

/// The short label of `rd`'s own revision, as a lock gives it.
fn own_short(rd: &ResolvedDeployment) -> Option<String> {
    let d = rd.revision.lock.as_deref()?;
    Some(d.strip_prefix("sha256:").unwrap_or(d).chars().take(12).collect())
}

/// The pool `job` runs, as its own revision compiled it: the stored revision
/// with that label in the observed state, else `rd` when `rd` is that
/// revision. Never head standing in for another revision.
fn pool_at_revision(rd: &ResolvedDeployment, observed: &Observed, job: &Job) -> Option<Value> {
    let compiled = match observed.running.iter().find(|r| r.short == job.revision) {
        Some(stored) => stored.compiled.clone(),
        None if own_short(rd).as_deref() == Some(job.revision.as_str()) => rd.to_json(),
        None => return None,
    };
    compiled.get("pools")?.as_array()?.iter().find(|p| {
        p.get("unit").and_then(|u| u.get("id")).and_then(Value::as_str) == Some(job.unit.as_str())
            || (job.pool.is_some() && p.get("name").and_then(Value::as_str) == job.pool.as_deref())
    }).cloned()
}

/// The devices one replica of `pool` (as compiled) holds, by class.
fn devices_per_replica(pool: &Value) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for g in pool.get("assignment").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(class), Some(n)) = (g.get("class").and_then(Value::as_str), g.get("devices-per-member").and_then(Value::as_u64)) {
            *out.entry(class.to_string()).or_insert(0) += n;
        }
    }
    out
}

fn seconds(d: Duration) -> String {
    format!("{}s", d.as_secs())
}

fn op(id: usize, kind: OpKind, job: &Job, after: Option<usize>) -> PlanOp {
    PlanOp {
        id: format!("o{id}"),
        op: kind,
        class: Some(Class::U),
        pools: job.pool.iter().cloned().collect(),
        units: vec![job.unit.clone()],
        revision: job.revision.clone(),
        after: after.map(|a| vec![format!("o{a}")]).unwrap_or_default(),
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

/// The name a job of `pool` is submitted as: the target's object name for
/// the pool (with the replica when the unit has several), and `-r<n>` after
/// its `n`th rotation.
fn job_name(record: &TargetRecord, rd: &ResolvedDeployment, pool: &str, replica: u64, replicas: u64, rotation: u64) -> String {
    let replica = (replicas > 1).then(|| replica.to_string());
    let base = pact_render::names::object_name(record, &rd.deployment, Some(pool), replica.as_deref());
    if rotation == 0 { base } else { format!("{base}-r{rotation}") }
}

/// The objects of one unit's jobs, as `<target>/<kind>/<name>`: every
/// object kind of the record but the endpoints file.
fn unit_objects(record: &TargetRecord, rd: &ResolvedDeployment, pool: &str, job: &Job, rotation: u64) -> Vec<String> {
    let mut out = Vec::new();
    for (key, kind) in &record.objects {
        if key == ENDPOINTS_OBJECT {
            continue;
        }
        for r in 0..job.replicas {
            out.push(format!("{}/{}/{}", record.name, kind.kind, job_name(record, rd, pool, r, job.replicas, rotation)));
        }
    }
    out.sort();
    out
}

/// The rotations `jobs` need on the substrate of `record`, given what is
/// observed: one per job, in the order they fall due (by replace-at, then
/// unit and revision), each reserving from the capacity the ones before it
/// left.
pub fn rotate_jobs(rd: &ResolvedDeployment, record: &TargetRecord, observed: &Observed, jobs: &[Job]) -> Vec<Rotation> {
    let Some(walltime) = limit(record, MAX_WALLTIME) else {
        return Vec::new();
    };
    let overlap = limit(record, ROTATE_BEFORE).unwrap_or_default().min(walltime);
    let mut due: Vec<(Tick, &Job)> = jobs
        .iter()
        .map(|j| (j.started_at.saturating_add(walltime.as_secs()).saturating_sub(overlap.as_secs()), j))
        .collect();
    due.sort();
    let mut free: BTreeMap<String, u64> = observed.capacity.iter().map(|(c, x)| (c.clone(), x.free)).collect();
    let endpoints = record.objects.get(ENDPOINTS_OBJECT).map(|o| {
        let name = pact_render::names::object_name(record, &rd.deployment, None, Some("endpoints"));
        format!("{}/{}/{name}", record.name, o.kind)
    });
    let mut out = Vec::new();
    for (replace_at, job) in due {
        let ends_at = job.started_at.saturating_add(walltime.as_secs());
        let compiled = pool_at_revision(rd, observed, job);
        let pool = job
            .pool
            .clone()
            .or_else(|| compiled.as_ref().and_then(|p| p.get("name")).and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        let next = job.rotations + 1;

        // reserve: the devices of every replica, for the overlap.
        let mut reserve = op(1, OpKind::Reserve, job, None);
        reserve.fence = observed.generation_seen;
        let need = compiled.as_ref().map(devices_per_replica).unwrap_or_default();
        if need.is_empty() {
            reserve.checks.push(format!(
                "{ON_STALL}: revision {} of unit '{}' is not in the observed state, so the devices its replacement needs are not known; the reservation waits at most until the job's walltime at {ends_at}",
                job.revision, job.unit
            ));
        }
        for (class, per) in &need {
            let wanted = per * job.replicas;
            match free.get_mut(class) {
                Some(f) if *f >= wanted => {
                    *f -= wanted;
                    reserve.checks.push(format!("{wanted} '{class}' device(s) held for the overlap"));
                }
                Some(f) => reserve.checks.push(format!(
                    "{ON_STALL}: {wanted} '{class}' device(s) wanted for the overlap and {f} free; the reservation waits at most until the job's walltime at {ends_at}"
                )),
                None => reserve.checks.push(format!(
                    "{ON_STALL}: {wanted} '{class}' device(s) wanted for the overlap and the free count of '{class}' is not observed; the reservation waits at most until the job's walltime at {ends_at}"
                )),
            }
        }

        // rotate: the same render at the unit's own revision.
        let mut build = op(2, OpKind::Rotate, job, Some(1));
        build.fence = observed.generation_seen;
        build.objects = unit_objects(record, rd, &pool, job, next);
        build.checks.push(format!("the render of revision {} submitted again, its job named with rotation {next}", job.revision));

        // verify: ready, at that revision, on the fingerprint it stored.
        let mut verify = op(3, OpKind::Verify, job, Some(2));
        verify.checks.push(format!("every replica of the replacement is ready at revision {}", job.revision));
        match compiled.as_ref().and_then(|p| p.get("engine")).and_then(|e| e.get("key")) {
            Some(key) => verify.checks.push(format!("it runs the engine key revision {} stored: {}", job.revision, canonical(key))),
            None => verify.checks.push(format!("it runs the engine key revision {} stored, which the observed state does not hold", job.revision)),
        }

        // shift: the endpoints file names the replacement; the ramp is kept.
        let mut shift = op(4, OpKind::ShiftSplit, job, Some(3));
        shift.objects = endpoints.iter().cloned().collect();
        shift.checks.push(format!("the endpoints file lists the replacement of '{}' at revision {}", job.unit, job.revision));
        for (split, share) in &observed.slice.split_shares {
            shift.checks.push(format!("split '{split}' kept at {share}"));
        }

        // retire: the old job drains within the overlap and ends.
        let mut retire = op(5, OpKind::Retire, job, Some(4));
        retire.objects = unit_objects(record, rd, &pool, job, job.rotations);
        retire.in_flight = Some("drain".to_string());
        retire.drain_within = Some(seconds(overlap));
        retire.checks.push(format!("the old job serves until the shift is observed, and at most until its walltime at {ends_at}"));

        out.push(Rotation {
            unit: job.unit.clone(),
            revision: job.revision.clone(),
            replace_at,
            overlap,
            ops: vec![reserve, build, verify, shift, retire],
        });
    }
    out
}

/// Whether a rotation's reservation waits on capacity: its `reserve` op
/// carries the [`ON_STALL`] check.
pub fn stalls(rotation: &Rotation) -> bool {
    rotation
        .ops
        .iter()
        .any(|o| o.op == OpKind::Reserve && o.checks.iter().any(|c| c.starts_with(ON_STALL)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Mutation, measured: reading a unit with no `started-at` as started at
    /// tick 0, or keeping a drained unit, fails this test (a second job is
    /// read).
    #[test]
    fn a_job_is_read_only_where_the_observation_says_when_it_started() {
        let units = json!([
            {"unit": "d#pool/p/unit", "pool": "p", "revision": "aaaaaaaaaaaa", "started-at": 100, "replicas": 2, "drained": false},
            {"unit": "d#pool/q/unit", "pool": "q", "revision": "aaaaaaaaaaaa", "drained": false},
            {"unit": "d#pool/r/unit", "pool": "r", "revision": "aaaaaaaaaaaa", "started-at": 5, "drained": true},
        ]);
        let jobs = jobs_of(&units);
        assert_eq!(jobs.len(), 1, "{jobs:?}");
        assert_eq!(jobs[0].started_at, 100);
        assert!(jobs.iter().all(|j| j.unit != "d#pool/r/unit"));
        assert_eq!((jobs[0].replicas, jobs[0].rotations), (2, 0));
    }
}
