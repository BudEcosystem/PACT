//! **Object names and the standard labels** (plan §3.2, §5.6).
//!
//! A target object's name is derived from the ids of what it holds, never
//! from a position: `dns(<deployment>-<pool>[-<suffix>])`, bounded by the
//! record's `limits.name-length` (63 when it says none). Every pod template a
//! renderer writes carries the four standard labels, so a gateway target, an
//! observer or a person can find the pods of one pool of one revision, and
//! the labels other targets in the set asked for.

pub use pact_loader::serving::resolved::ids::dns;
use pact_loader::serving::resolved::ids::{hex, pool as pool_id, unit as unit_id};

use crate::contract::{Lock, PodLabel, ResolvedDeployment};
use crate::record::TargetRecord;
use pact_loader::serving::resolved::PoolNode;

/// Whether every pod of `pool`'s members answers calls: a unit of one
/// machine, or an engine that serves from every rank.
pub fn every_pod_serves(pool: &PoolNode) -> bool {
    pool.unit.pods <= 1 || pool.engine.launch.as_ref().is_some_and(|l| l.serves_from == "every-rank")
}

/// Whether `wanted` asks for a label on the serving pods only of `pool`.
pub fn wants_serving_only(pool: &str, wanted: &[PodLabel]) -> bool {
    wanted.iter().any(|w| w.pool == pool && w.serving)
}

/// The label naming the deployment.
pub const DEPLOYMENT: &str = "pact/deployment";
/// The label naming the pool.
pub const POOL: &str = "pact/pool";
/// The label naming the unit: the first twelve hex digits of sha256 of its id.
pub const UNIT: &str = "pact/unit";
/// The value of [`UNIT`] for the unit `id`.
pub fn unit_label(id: &str) -> String {
    hex(id.as_bytes())[..12].to_string()
}

/// The label naming the revision: the lock digest's first twelve hex digits.
pub const REVISION: &str = "pact/revision";
/// The label a gateway target asks for on the pods that answer calls, when
/// some pod of a pool does not (a worker of a member that serves from its
/// leader).
pub const SERVES: &str = "pact/serves";
/// The label of the pods of a picker a gateway target starts.
pub const PICKER: &str = "pact/picker";
/// The label naming the fence generation a revision was rendered under
/// (docs/102 §8.7 rule 9): written only when the planner set
/// `revision.generation`, so `pact render` never writes it.
pub const GENERATION: &str = "pact/generation";
/// The label a target's own objects carry on a unit the engine agent has
/// drained. Read back by `observe`; never written by a renderer.
pub const DRAINED: &str = "pact/drained";

/// The name of an object for `pool` of deployment `d` (and a `suffix` for a
/// second object of the same pool), as the record's target takes names.
pub fn object_name(record: &TargetRecord, d: &str, pool: Option<&str>, suffix: Option<&str>) -> String {
    let mut text = d.to_string();
    let mut id = d.to_string();
    if let Some(p) = pool {
        text.push('-');
        text.push_str(p);
        id = pool_id(d, p);
    }
    if let Some(s) = suffix {
        text.push('-');
        text.push_str(s);
        id.push('/');
        id.push_str(s);
    }
    dns(&text, &id, record.name_length())
}

/// The standard labels of the pods of `pool`, then every label `wanted` asks
/// for that pool, sorted by key; a wanted key that is a standard one is left
/// out.
pub fn pod_labels(rd: &ResolvedDeployment, lock: &Lock, pool: &str, wanted: &[PodLabel]) -> Vec<(String, String)> {
    pod_labels_of(rd, lock, pool, wanted, true)
}

/// [`pod_labels`] for pods that answer calls (`serves`) or that do not: a
/// label asked for the serving pods only is left off the others.
pub fn pod_labels_of(rd: &ResolvedDeployment, lock: &Lock, pool: &str, wanted: &[PodLabel], serves: bool) -> Vec<(String, String)> {
    let d = &rd.deployment;
    let mut out = vec![
        (DEPLOYMENT.to_string(), dns(d, d, 63)),
        (POOL.to_string(), dns(pool, &pool_id(d, pool), 63)),
        (UNIT.to_string(), unit_label(&unit_id(d, pool))),
        (REVISION.to_string(), lock.short()),
    ];
    if let Some(g) = rd.revision.generation {
        out.push((GENERATION.to_string(), g.to_string()));
    }
    for w in wanted.iter().filter(|w| w.pool == pool && (serves || !w.serving)) {
        if !out.iter().any(|(k, _)| *k == w.key) {
            out.push((w.key.clone(), w.value.clone()));
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: writing `pact/generation` whatever the revision
    /// says (as `0` when unset) fails the first assertion, and every phase-2
    /// golden with it; never writing it fails the second.
    #[test]
    fn the_generation_label_is_written_only_when_the_planner_set_one() {
        let mut rd = ResolvedDeployment {
            deployment: "d".into(),
            ..ResolvedDeployment::default()
        };
        let lock = Lock::default();
        let keys = |labels: Vec<(String, String)>| labels.into_iter().map(|(k, _)| k).collect::<Vec<_>>();
        assert!(!keys(pod_labels(&rd, &lock, "p", &[])).contains(&GENERATION.to_string()));
        rd.revision.generation = Some(7);
        let labels = pod_labels(&rd, &lock, "p", &[]);
        assert!(labels.contains(&(GENERATION.to_string(), "7".to_string())), "{labels:?}");
        assert!(!keys(labels).contains(&DRAINED.to_string()), "a renderer never writes `pact/drained`");
    }
}
