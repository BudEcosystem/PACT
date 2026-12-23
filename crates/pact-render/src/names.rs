//! **Object names and the standard labels** (plan §3.2, §5.6).
//!
//! A target object's name is derived from the ids of what it holds, never
//! from a position: `dns(<deployment>-<pool>[-<suffix>])`, bounded by the
//! record's `limits.name-length` (63 when it says none). Every pod template a
//! renderer writes carries the three standard labels, so a gateway target, an
//! observer or a person can find the pods of one pool, the labels other
//! targets in the set asked for, and a digest of what is written for those pods
//! alone ([`CONTENTS`]).
//!
//! The revision and the fence generation are never on a pod template: they
//! move with every change to the deployment, and a template that moves restarts
//! its pods. They are on the object that holds the template ([`stamp`]), where
//! `observe` reads them back ([`stamped`]).

pub use pact_loader::serving::resolved::ids::dns;
use pact_loader::serving::resolved::ids::{hex, pool as pool_id, unit as unit_id};

use crate::contract::{Lock, PodLabel, ResolvedDeployment};
use crate::record::TargetRecord;
use pact_loader::serving::resolved::PoolNode;
use pact_loader::serving::resolved::json::canonical;
use serde_json::Value;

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

/// The label of a pod naming what is written for it: a digest of its own
/// template and of the models it loads. It moves when, and only when, the pod
/// must be replaced, so a change to one pool restarts no other pool's pods; a
/// model whose files changed where they were still restarts what loads it.
pub const CONTENTS: &str = "pact/contents";
/// The label naming the revision, on every object: the lock digest's first
/// twelve hex digits.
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

/// What every object of a render carries of the revision it was written for:
/// its name, and the fence generation when the planner set one.
pub fn stamp(rd: &ResolvedDeployment, lock: &Lock) -> Vec<(&'static str, String)> {
    let mut out = vec![(REVISION, lock.short())];
    out.extend(rd.revision.generation.map(|g| (GENERATION, g.to_string())));
    out
}

/// `key` of [`stamp`] as `object` carries it; for an object written before
/// the revision was kept there, as the labels of its pod template do.
pub fn stamped(object: &Value, template: Option<&Value>, key: &str) -> Option<String> {
    let own = object.get("metadata").and_then(|m| m.get("labels"));
    own.and_then(|l| l.get(key)).or_else(|| template.and_then(|l| l.get(key))).and_then(Value::as_str).map(str::to_string)
}

/// The value of [`CONTENTS`] for pods written as `templates`, which start
/// `pool` (or no engine): the templates, and what of the files the pool loads
/// a template names and does not show — each model's `facts.fingerprint`, and
/// the lock's digest of each artefact its settings name. Nothing else of a
/// model's row is read: another price restarts no pod.
pub fn contents(rd: &ResolvedDeployment, lock: &Lock, pool: Option<&PoolNode>, templates: &[&Value]) -> String {
    let mut text: String = templates.iter().map(|t| format!("{}\n", canonical(t))).collect();
    if let Some(p) = pool {
        for m in rd.models.iter().filter(|m| p.models.contains(&m.name)) {
            if let Some(files) = m.facts.get("fingerprint") {
                text.push_str(&format!("{} {files}\n", m.name));
            }
        }
        let named = |a: &str| p.engine.settings.iter().any(|s| s.value.split([',', ' ']).any(|v| v.trim() == a));
        for (key, digest) in &lock.inputs {
            if key.strip_prefix("records/artefacts/").is_some_and(named) {
                text.push_str(&format!("{key} {digest}\n"));
            }
        }
    }
    hex(text.as_bytes())[..12].to_string()
}

/// The standard labels of the pods of `pool`, then every label `wanted` asks
/// for that pool, sorted by key; a wanted key that is a standard one is left
/// out.
pub fn pod_labels(rd: &ResolvedDeployment, pool: &str, wanted: &[PodLabel]) -> Vec<(String, String)> {
    pod_labels_of(rd, pool, wanted, true)
}

/// [`pod_labels`] for pods that answer calls (`serves`) or that do not: a
/// label asked for the serving pods only is left off the others.
pub fn pod_labels_of(rd: &ResolvedDeployment, pool: &str, wanted: &[PodLabel], serves: bool) -> Vec<(String, String)> {
    let d = &rd.deployment;
    let mut out = vec![
        (DEPLOYMENT.to_string(), dns(d, d, 63)),
        (POOL.to_string(), dns(pool, &pool_id(d, pool), 63)),
        (UNIT.to_string(), unit_label(&unit_id(d, pool))),
    ];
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
    use pact_loader::serving::resolved::{ModelFacts, SettingNode};

    /// Mutation, measured: writing `pact/generation` whatever the revision
    /// says (as `0` when unset) fails the first assertion, and every golden
    /// with it; never writing it fails the second; writing either of them on
    /// a pod fails the last.
    #[test]
    fn a_revision_is_on_the_object_and_on_no_pod() {
        let mut rd = ResolvedDeployment {
            deployment: "d".into(),
            ..ResolvedDeployment::default()
        };
        let lock = Lock::default();
        assert_eq!(stamp(&rd, &lock), [(REVISION, lock.short())]);
        rd.revision.generation = Some(7);
        assert_eq!(stamp(&rd, &lock), [(REVISION, lock.short()), (GENERATION, "7".to_string())]);
        let labels = pod_labels(&rd, "p", &[]);
        let keys: Vec<&str> = labels.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, [DEPLOYMENT, POOL, UNIT]);
    }

    /// Mutation, measured: `contents` leaving the fingerprint out fails the
    /// second assertion, taking every model whoever loads it the third, and
    /// leaving the artefacts out the last.
    #[test]
    fn a_pod_is_named_by_its_template_and_the_files_it_loads() {
        let pod = serde_json::json!({"spec": {"containers": []}});
        let mut pool = PoolNode { models: vec!["m".into()], ..PoolNode::default() };
        pool.engine.settings = vec![SettingNode { value: "graphs-a".into(), ..SettingNode::default() }];
        let of = |m: &str, other: &str, artefact: &str| {
            let row = |name: &str, files: &str| ModelFacts {
                name: name.into(),
                facts: [("fingerprint".to_string(), files.to_string())].into(),
                ..ModelFacts::default()
            };
            let rd = ResolvedDeployment { models: vec![row("m", m), row("other", other)], ..ResolvedDeployment::default() };
            let lock = Lock { inputs: [("records/artefacts/graphs-a".to_string(), artefact.to_string())].into(), ..Lock::default() };
            contents(&rd, &lock, Some(&pool), &[&pod])
        };
        assert_eq!(of("1", "1", "1").len(), 12);
        assert_ne!(of("1", "1", "1"), of("2", "1", "1"), "the model it loads has other files");
        assert_eq!(of("1", "1", "1"), of("1", "2", "1"), "a model it does not load changes nothing");
        assert_ne!(of("1", "1", "1"), of("1", "1", "2"), "the artefact it loads is another");
    }
}
