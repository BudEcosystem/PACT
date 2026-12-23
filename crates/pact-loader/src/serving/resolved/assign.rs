//! A pool's assignment onto the cluster's devices and levels (docs/102 §6.3,
//! `assign`; §6.7).
//!
//! **Which classes.** The classes that answer each of the pool's device lines
//! ([`crate::serving::fit::asks`]), in the order the lines are written; the
//! classes that answer one line by `needs:` alone (or a pool that asks for
//! no device in particular) in name order, so reordering the cluster's
//! classes moves nothing. A pool on `alternatives: mix` is placed on every one
//! of them at once: one group each. Otherwise (`first-that-fits`) on the first
//! whose memory budget is not over ([`crate::hardware::unit_fit`]), or the
//! first when every one is over (the checker has refused that already).
//!
//! **How many on each.** The pool's `replicas.pools.<p>.at-least` goes to its
//! one group; a mixed pool's is dealt out round-robin over its groups in the
//! order listed, one member at a time, so the first class takes the first of
//! what is left over ([`split`]).
//!
//! **What each group holds.** Devices and machines per member (the sum over
//! a heterogeneous unit's members); the keep-together level, kept only when
//! the cluster has that level and, for a member across machines, one of it
//! holds machines ([`crate::serving::fit::holds_machines`]); its mode (`pack`
//! when not written); the spread level; the share of a device the line asks
//! for and the cluster's `sharing`; and the fit on that class: `fits`, `over`,
//! `unknown` (a term written `unknown`) or `undecided` (the class says
//! nothing to hold the terms to), with the terms.
//!
//! **What a renderer asks the substrate for** ([`placement`]): the class's
//! per-node and scale-up counts, its name on each substrate (`requested-as`),
//! its platform, its CPU facts (cores, sockets, NUMA domains, instruction
//! sets), and the static launch variables of the unit's layout ([`statics`]),
//! which a renderer writes as literals.

use std::collections::BTreeMap;

use pact_doc::{Node, Value};

use super::{AssignmentGroup, FitFact, PlatformUse, TermFact, ids};
use crate::hardware::{ClassFit, UnitFit, unit_fit};
use crate::serving::fit::{self, Ask};
use crate::serving::{Catalogue, Merged, at, text_of, words};

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn int(node: Option<&Node>) -> Option<i64> {
    match node.map(|n| &n.value) {
        Some(Value::Int(i)) => Some(*i),
        _ => None,
    }
}

fn num(node: Option<&Node>) -> Option<f64> {
    match node.map(|n| &n.value) {
        Some(Value::Int(i)) => Some(*i as f64),
        Some(Value::Float(f)) => Some(*f),
        _ => None,
    }
}

fn cluster_of<'a>(cat: &Catalogue<'a>, merged: &Merged) -> Option<&'a Node> {
    cat.cluster(&merged.node.get("cluster").and_then(text_of)?)
}

fn pool_node<'a>(merged: &'a Merged, pool: &str) -> Option<&'a Node> {
    fit::pools(&merged.node)
        .into_iter()
        .find(|(name, _)| *name == pool)
        .map(|(_, p)| p)
}

/// Every class the pool may run on, in its order of preference, with the
/// share of a device the line that names it asks for.
fn candidates(cluster: &Node, pool: &Node) -> Vec<(String, Option<f64>)> {
    let mut out: Vec<(String, Option<f64>)> = Vec::new();
    for Ask { line, classes, .. } in fit::asks(cluster, pool) {
        let mut names: Vec<&str> = classes.iter().map(|(n, _)| *n).collect();
        if line.is_none_or(|l| l.get("class").is_none()) {
            names.sort_unstable();
        }
        let share = line.and_then(|l| num(l.get("share")));
        for name in names {
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.to_string(), share));
            }
        }
    }
    out
}

/// The classes pool `pool` is placed on: every class it may run on for a
/// pool on `alternatives: mix`, else the first that fits (see the module
/// notes). Empty for a pool run outside, or a deployment with no cluster.
pub fn classes(cat: &Catalogue, merged: &Merged, pool: &str) -> Vec<String> {
    let (Some(cluster), Some(node)) = (cluster_of(cat, merged), pool_node(merged, pool)) else {
        return Vec::new();
    };
    let all: Vec<String> = candidates(cluster, node).into_iter().map(|(n, _)| n).collect();
    if fit::is_mix(node) {
        return all;
    }
    let fitted = unit_fit(cat, merged, pool, &[]);
    let fits = |class: &String| {
        fitted
            .as_ref()
            .and_then(|f| f.classes.iter().find(|c| &c.class == class))
            .is_none_or(|c| c.over().is_none())
    };
    all.iter()
        .find(|c| fits(c))
        .or_else(|| all.first())
        .cloned()
        .into_iter()
        .collect()
}

/// `at_least` members dealt out round-robin over `groups` groups in order:
/// each takes one in turn, so the first takes the first of what is left over.
/// `[5 over 3] = [2, 2, 1]`, `[5 over 2] = [3, 2]`, `[1 over 2] = [1, 0]`.
pub fn split(at_least: i64, groups: usize) -> Vec<i64> {
    if groups == 0 {
        return Vec::new();
    }
    let n = i64::try_from(groups).unwrap_or(i64::MAX);
    let at_least = at_least.max(0);
    (0..n)
        .map(|i| at_least / n + i64::from(i < at_least % n))
        .collect()
}

/// The static launch variables of a member of `pods` machines with
/// `devices_per_pod` devices on each, split as `parallel` (docs/102 §4.5;
/// `spec/serving-fit.yaml` `launch-variables:` rows with `static: yes`):
/// `nodes`, `devices-per-node`, `world-size`, `dp-size` (the `dp` way of
/// splitting, one when the layout has none) and `dp-local` (the data-parallel
/// ranks one machine holds, at least one).
pub fn statics(pods: u64, devices_per_pod: u64, parallel: &BTreeMap<String, i64>) -> BTreeMap<String, u64> {
    let nodes = pods.max(1);
    let per_node = devices_per_pod.max(1);
    let dp = parallel
        .get("dp")
        .copied()
        .and_then(|d| u64::try_from(d).ok())
        .unwrap_or(1)
        .max(1);
    BTreeMap::from([
        ("devices-per-node".to_string(), per_node),
        ("dp-local".to_string(), (dp / nodes).max(1)),
        ("dp-size".to_string(), dp),
        ("nodes".to_string(), nodes),
        ("world-size".to_string(), nodes.saturating_mul(per_node)),
    ])
}

/// What a renderer asks a substrate for, for one pool on one class.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Placement {
    pub class: String,
    pub kind: Option<String>,
    pub per_node: Option<i64>,
    pub scale_up: Option<i64>,
    /// substrate → the substrate's name for the device.
    pub requested_as: BTreeMap<String, String>,
    pub platform: Option<PlatformUse>,
    pub cores: Option<i64>,
    pub sockets: Option<i64>,
    pub numa_nodes: Option<i64>,
    pub instructions: Vec<String>,
    /// The static launch variables of one member ([`statics`]).
    pub statics: BTreeMap<String, u64>,
}

/// The placement of pool `pool` on class `class` of the deployment's cluster.
pub fn placement(cat: &Catalogue, merged: &Merged, pool: &str, class: &str) -> Option<Placement> {
    let node = pool_node(merged, pool)?;
    let c = cluster_of(cat, merged)?.get("devices")?.get(class)?;
    let (pods, per_pod) = fit::unit_size(node);
    let parallel: BTreeMap<String, i64> = super::fields::entries(node.get("unit").and_then(|u| u.get("parallel")))
        .into_iter()
        .filter_map(|(k, v)| int(Some(v)).map(|i| (k.clone(), i)))
        .collect();
    Some(Placement {
        class: class.to_string(),
        kind: text(c, "kind"),
        per_node: int(c.get("per-node")),
        scale_up: int(c.get("scale-up")),
        requested_as: super::fields::entries(c.get("requested-as"))
            .into_iter()
            .filter_map(|(k, v)| text_of(v).map(|t| (k.clone(), t)))
            .collect(),
        platform: c.get("platform").and_then(|p| {
            Some(PlatformUse {
                name: text(p, "name")?,
                version: text(p, "version"),
            })
        }),
        cores: int(c.get("cores")),
        sockets: int(c.get("sockets")),
        numa_nodes: int(c.get("numa-nodes")),
        instructions: words(c.get("instructions")),
        statics: statics(pods, per_pod, &parallel),
    })
}

/// The fit verdict of one class, in the words the resolved deployment uses.
fn verdict(class: Option<&ClassFit>) -> &'static str {
    match class {
        None => "undecided",
        Some(c) if c.over().is_some() => "over",
        Some(c) if c.unknown().is_some() => "unknown",
        Some(c) if c.verdicts.is_empty() => "undecided",
        Some(_) => "fits",
    }
}

fn fit_on(fitted: Option<&UnitFit>, class: &str) -> FitFact {
    let mut fact = FitFact {
        verdict: verdict(fitted.and_then(|f| f.classes.iter().find(|c| c.class == class))).to_string(),
        terms: fitted
            .map(|f| {
                f.terms
                    .iter()
                    .map(|t| TermFact {
                        what: t.what.clone(),
                        bytes: t.bytes,
                        on_host: t.on_host,
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    // By name: an engine record's terms are a map, and the order its keys
    // are written in moves no digest, so it may move no byte here.
    fact.terms.sort_by(|a, b| (&a.what, a.on_host, a.bytes).cmp(&(&b.what, b.on_host, b.bytes)));
    fact
}

/// The assignment groups of pool `pool`, one per class it is placed on
/// ([`classes`]), sorted by id. Empty for a pool run outside.
pub fn assign(cat: &Catalogue, merged: &Merged, pool: &str) -> Vec<AssignmentGroup> {
    let (Some(cluster), Some(node)) = (cluster_of(cat, merged), pool_node(merged, pool)) else {
        return Vec::new();
    };
    let chosen = classes(cat, merged, pool);
    let shares: BTreeMap<String, Option<f64>> = candidates(cluster, node).into_iter().collect();
    let fitted = unit_fit(cat, merged, pool, &[]);
    let (pods, _) = fit::unit_size(node);
    let devices = fit::unit_devices(node);
    let levels: BTreeMap<String, Vec<String>> = super::fields::entries(cluster.get("levels"))
        .into_iter()
        .map(|(k, v)| (k.clone(), words(v.get("contains"))))
        .collect();
    let placement = node.get("runs-on");
    let together = placement.and_then(|p| p.get("keep-together"));
    let keep_together = together
        .and_then(|t| text(t, "level"))
        .filter(|l| levels.contains_key(l) && (pods <= 1 || fit::holds_machines(&levels, l)));
    let keep_together_mode = keep_together
        .as_ref()
        .map(|_| together.and_then(|t| text(t, "mode")).unwrap_or_else(|| "pack".to_string()));
    let spread_over = placement
        .and_then(|p| text(p, "spread-over"))
        .filter(|l| levels.contains_key(l));
    let sharing = placement.and_then(|p| text(p, "sharing"));
    let at_least = at(&merged.node, &format!("replicas.pools.{pool}.at-least")).and_then(|n| int(Some(n)));
    let counts: Vec<Option<i64>> = match at_least {
        Some(n) if fit::is_mix(node) => split(n, chosen.len()).into_iter().map(Some).collect(),
        other => vec![other; chosen.len()],
    };
    let mut out: Vec<AssignmentGroup> = chosen
        .iter()
        .zip(counts)
        .map(|(class, members_at_least)| AssignmentGroup {
            id: ids::assignment(&merged.name, pool, class),
            class: class.clone(),
            devices_per_member: devices,
            machines_per_member: pods,
            members_at_least,
            keep_together: keep_together.clone(),
            keep_together_mode: keep_together_mode.clone(),
            spread_over: spread_over.clone(),
            share: shares.get(class).copied().flatten(),
            sharing: sharing.clone(),
            fit: fit_on(fitted.as_ref(), class),
            placement: self::placement(cat, merged, pool, class).unwrap_or_default(),
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_dealt_round_robin_the_first_class_first() {
        assert_eq!(split(5, 3), vec![2, 2, 1]);
        assert_eq!(split(5, 2), vec![3, 2]);
        assert_eq!(split(4, 2), vec![2, 2]);
        assert_eq!(split(1, 2), vec![1, 0]);
        assert_eq!(split(0, 2), vec![0, 0]);
        assert!(split(3, 0).is_empty());
        assert_eq!(split(7, 3).iter().sum::<i64>(), 7, "nothing is lost");
    }

    #[test]
    fn the_static_launch_variables_follow_the_layout() {
        let layout = BTreeMap::from([("tp".to_string(), 4), ("dp".to_string(), 4)]);
        let s = statics(2, 8, &layout);
        assert_eq!(s["nodes"], 2);
        assert_eq!(s["devices-per-node"], 8);
        assert_eq!(s["world-size"], 16);
        assert_eq!(s["dp-size"], 4);
        assert_eq!(s["dp-local"], 2);
        let one = statics(1, 2, &BTreeMap::new());
        assert_eq!((one["dp-size"], one["dp-local"], one["world-size"]), (1, 1, 2));
    }
}
