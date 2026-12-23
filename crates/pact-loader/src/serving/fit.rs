//! **Fit** of the serving extension (docs/101, docs/102).
//!
//! What a deployment asks of the machines, against what the cluster record
//! says they are: a layout against the devices of its unit, replica bounds
//! that have to hold together, devices two pools share, a device asked for by
//! class or by facts, a unit that spans machines, and a pool that runs on
//! several kinds of device at once (docs/101 §4.3, §4.7, §4.11c, §4.11n,
//! §4.11o, §8.1 rules 7, 10 and 13; docs/102 §4.5, §6.7). The memory budget is
//! the sixth question and lives beside the other memory readings, in
//! [`crate::hardware`].
//!
//! Every reading that has to mean one thing in every runtime is held to a row
//! of `spec/serving-fit.yaml` (`layouts:`, `shares:`, `replicas:`,
//! `devices:`) by a test at the bottom of this file.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-layout-that-does-not-fill-its-unit` | `unit.parallel` (or a `unit.modes.<m>.parallel`), under the engine's axis relations, does not come to `pods × devices-per-pod`; an axis `within` another that does not divide it; an axis on the `same-ranks-as` another larger than the layout; a `within` axis written outside its axis in `nesting:`, or `nesting:` naming an axis the layout lacks |
//! | `serving/replicas-that-cannot-all-hold` | the pools' `at-least`/`at-most`, the `ratio` bounds and `devices-at-most` have no whole-number solution; the bounds that conflict are named |
//! | `serving/shares-over-one-device` | pools that share devices take more than all of one; a pool that names itself in `shares-devices-with`; a `sharing` the cluster does not list; a share of a device on a pool that shares nothing; a share outside (0, 1] |
//! | `serving/a-mix-promises-its-slowest` | a pool on `alternatives: mix` chosen by a scorer that looks at kept state; a `sessions-at-once-at-least` above `at-least` members × the slowest class's published figure |
//! | `serving/a-device-asked-for-that-no-class-has` | a device request with no `class:` and no fact under `needs:`; a `count:` that is not the unit's `devices-per-pod`; `runs-on.devices[].class` not in the cluster; `needs:` no class has; `devices-per-pod` above the class's `per-node` |
//! | `serving/a-unit-across-nodes-with-nothing-keeping-it-together` | `pods` above one with no `runs-on.keep-together`, or with a level that cannot hold two machines |
//! | `serving/a-name-for-nothing` | a `replicas.pools` key or a `ratio` end that names no pool; a `keep-together.level` or `spread-over` the cluster has no level of |
//! | `serving/an-outside-pool-sized-here` | a pool marked `outside: yes` writes `unit`, `runs-on`, `memory` or `precision`: what it runs on is someone else's, and nothing here would check it |

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Severity};
use pact_doc::{Map, Node, Value};

use super::capability::{self, Lookup};
use super::{Basis, Catalogue, Merged, decide_on, span_of, text_of, words};

pub const LAYOUT: &str = "serving/a-layout-that-does-not-fill-its-unit";
/// The largest count the schema reads: a whole number of at most fifteen
/// digits.
const COUNTABLE: u64 = 999_999_999_999_999;
pub const REPLICAS: &str = "serving/replicas-that-cannot-all-hold";
pub const SHARES: &str = "serving/shares-over-one-device";
pub const MIX: &str = "serving/a-mix-promises-its-slowest";
pub const DEVICE: &str = "serving/a-device-asked-for-that-no-class-has";
pub const ACROSS: &str = "serving/a-unit-across-nodes-with-nothing-keeping-it-together";
pub const NAME: &str = "serving/a-name-for-nothing";
pub const OUTSIDE: &str = "serving/an-outside-pool-sized-here";

/// The level every cluster calls one machine.
const NODE: &str = "node";

/// Every rule of this module, and the memory budget, over every merged
/// deployment and package fixture.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    for deployment in resolved {
        let cluster = deployment
            .node
            .get("cluster")
            .and_then(text_of)
            .and_then(|name| cat.cluster(&name).map(|node| (name, node)));
        let cluster = cluster.as_ref().map(|(name, node)| Cluster { name, node });
        for (name, pool) in pools(&deployment.node) {
            layout_of_pool(cat, name, pool, diags);
            if let Some(cluster) = &cluster {
                devices_of_pool(cluster, name, pool, diags);
                across_nodes(cluster, name, pool, diags);
                mix_of_pool(cat, deployment, cluster, name, pool, diags);
            }
        }
        if let Some(cluster) = &cluster {
            shares(cluster, &deployment.node, diags);
            crate::hardware::check_units(cat, deployment, cluster.node, diags);
        }
        replicas(&deployment.node, diags);
        outside_pools(&deployment.node, diags);
    }
}

/// A pool this deployment hands work to and does not run says nothing about
/// the machines it runs on: every check of a unit, a device or memory skips
/// it, so a line that read as checked would be checked by nobody.
fn outside_pools(deployment: &Node, diags: &mut Diagnostics) {
    for (name, entry) in deployment.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let pool = &entry.node;
        if pool.get("outside").and_then(text_of).as_deref() != Some("yes") {
            continue;
        }
        for field in ["unit", "runs-on", "memory", "precision"] {
            let Some(span) = pool.get(field).and(span_of(pool, field)) else {
                continue;
            };
            diags.push(Diagnostic::error(
                OUTSIDE,
                span,
                format!(
                    "Pool '{name}' is marked `outside: yes` — this deployment hands it work and \
                     does not run it — and it writes `{field}:`, which no check reads for a pool \
                     run elsewhere."
                ),
                format!(
                    "Take `{field}:` out of pool '{name}', or take `outside: yes` out if this \
                     deployment runs the pool itself."
                ),
            ));
        }
    }
}

/// The cluster a deployment names, found.
pub(crate) struct Cluster<'a> {
    pub name: &'a str,
    pub node: &'a Node,
}

/// The pools a deployment runs itself, by name. A pool marked `outside: yes`
/// is handed work and run by someone else, so nothing here holds it to a
/// device.
pub(crate) fn pools(deployment: &Node) -> Vec<(&str, &Node)> {
    deployment
        .get("pools")
        .and_then(Node::as_map)
        .map(|m| {
            m.iter()
                .filter(|(_, e)| e.node.get("outside").and_then(text_of).as_deref() != Some("yes"))
                .map(|(k, e)| (k.as_str(), &e.node))
                .collect()
        })
        .unwrap_or_default()
}

fn whole(node: Option<&Node>) -> Option<i64> {
    match node.map(|n| &n.value) {
        Some(Value::Int(i)) => Some(*i),
        _ => None,
    }
}

fn number(node: Option<&Node>) -> Option<f64> {
    match node.map(|n| &n.value) {
        Some(Value::Int(i)) => Some(*i as f64),
        Some(Value::Float(f)) => Some(*f),
        _ => None,
    }
}

/// A number as a reader would write it: `0.5`, `2`, `1.2`.
fn shown(x: f64) -> String {
    let rounded = (x * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// Names as a reader would list them: `'a'`, `'a' and 'b'`, `'a', 'b' and 'c'`.
fn listed<S: AsRef<str>>(names: &[S]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{}'", n.as_ref())).collect();
    match quoted.len() {
        0 => "none".to_string(),
        1 => quoted[0].clone(),
        n => format!("{} and {}", quoted[..n - 1].join(", "), quoted[n - 1]),
    }
}

/// The members of a pool's unit (`unit.members`), in the order written. Empty
/// for a unit of one member running all the pool's work.
pub(crate) fn members(pool: &Node) -> Vec<(&str, &Node)> {
    pool.get("unit")
        .and_then(|u| u.get("members"))
        .and_then(Node::as_map)
        .map(|m| m.iter().map(|(k, e)| (k.as_str(), &e.node)).collect())
        .unwrap_or_default()
}

/// How many machines one member of a unit spans, and how many devices it
/// uses on each: each one when it is left out.
pub(crate) fn member_size(member: &Node) -> (u64, u64) {
    let pods = whole(member.get("pods")).filter(|n| *n >= 1).unwrap_or(1) as u64;
    let per_pod = whole(member.get("devices-per-pod"))
        .filter(|n| *n >= 1)
        .unwrap_or(1) as u64;
    (pods, per_pod)
}

/// The devices one member of the pool holds over all its machines: `pods ×
/// devices-per-pod`, or, for a unit of several members, the sum of theirs.
pub(crate) fn unit_devices(pool: &Node) -> u64 {
    let members = members(pool);
    if members.is_empty() {
        let (pods, per_pod) = unit_size(pool);
        return pods.saturating_mul(per_pod);
    }
    members
        .iter()
        .map(|(_, m)| {
            let (pods, per_pod) = member_size(m);
            pods.saturating_mul(per_pod)
        })
        .fold(0, u64::saturating_add)
}

/// How many machines one member spans, and how many devices it uses on each.
///
/// `pods` is one when it is left out. `devices-per-pod` is the count of the
/// first device the pool asks for when it is left out, and one when that is
/// left out too. For a unit of several members (`unit.members`), the machines
/// are the sum of the members' and the devices on each the most any member
/// puts on one machine; its devices are [`unit_devices`].
pub(crate) fn unit_size(pool: &Node) -> (u64, u64) {
    let members = members(pool);
    if !members.is_empty() {
        let sizes: Vec<(u64, u64)> = members.iter().map(|(_, m)| member_size(m)).collect();
        let pods = sizes.iter().map(|(p, _)| *p).fold(0, u64::saturating_add).max(1);
        let per_pod = sizes.iter().map(|(_, d)| *d).max().unwrap_or(1);
        return (pods, per_pod);
    }
    let unit = pool.get("unit");
    let pods = whole(unit.and_then(|u| u.get("pods")))
        .filter(|n| *n >= 1)
        .unwrap_or(1) as u64;
    let first_count = pool
        .get("runs-on")
        .and_then(|r| r.get("devices"))
        .and_then(Node::as_list)
        .and_then(|l| l.first())
        .and_then(|d| whole(d.get("count")));
    let per_pod = whole(unit.and_then(|u| u.get("devices-per-pod")))
        .or(first_count)
        .filter(|n| *n >= 1)
        .unwrap_or(1) as u64;
    (pods, per_pod)
}

/// A report on a check that rested on a token nobody sourced or a baseline
/// record: what it would have refused is said, and nothing fails.
fn decided(basis: Basis, d: Diagnostic) -> Diagnostic {
    match basis {
        Basis::Unsourced if d.severity == Severity::Error => {
            let mut d = d;
            d.severity = Severity::Note;
            d.message = format!(
                "{} (the engine's record gives no source for how this way of splitting uses \
                 devices, so this is reported, not enforced)",
                d.message.trim_end()
            );
            d
        }
        _ => decide_on(basis, d),
    }
}

// ---------------------------------------------------------------------------
// Layouts (rule 10)
// ---------------------------------------------------------------------------

/// How one way of splitting uses devices against the others, as the engine's
/// `parallel-axes.<axis>.occupies` (and `of`) says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Occupies {
    /// It takes devices of its own: the layout's devices are multiplied by it.
    Multiplies,
    /// It splits each group of another axis further, on the same devices.
    Within(String),
    /// It runs over the very ranks another axis runs over.
    SameRanksAs(String),
}

impl Occupies {
    /// Read from an axis token: `occupies:` and `of:`. An axis whose record
    /// says nothing, or names no other axis, multiplies.
    pub fn of_token(token: &Node) -> Occupies {
        let of = token.get("of").and_then(text_of);
        match (token.get("occupies").and_then(text_of).as_deref(), of) {
            (Some("within"), Some(of)) => Occupies::Within(of),
            (Some("same-ranks-as"), Some(of)) => Occupies::SameRanksAs(of),
            (Some("multiplies"), _) | (_, _) => Occupies::Multiplies,
        }
    }
}

/// What is wrong with a layout besides its count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutFault {
    /// `axis` sits within `of`, and its size does not divide `of`'s.
    DoesNotDivide {
        axis: String,
        size: u64,
        of: String,
        of_size: u64,
    },
    /// `axis` uses the ranks of `of`, and is larger than the layout.
    MoreRanksThanTheLayout {
        axis: String,
        size: u64,
        of: String,
        devices: u64,
    },
    /// `nesting` lists `axis` outside the axis it sits within.
    NestedOutside { axis: String, of: String },
    /// `nesting` names an axis the layout does not split by.
    NestingNamesNothing { axis: String },
}

impl LayoutFault {
    /// The word a row of `spec/serving-fit.yaml` uses for it.
    pub fn word(&self) -> &'static str {
        match self {
            LayoutFault::DoesNotDivide { .. } => "does-not-divide",
            LayoutFault::MoreRanksThanTheLayout { .. } => "more-ranks-than-the-layout",
            LayoutFault::NestedOutside { .. } => "nested-outside",
            LayoutFault::NestingNamesNothing { .. } => "nesting-names-nothing",
        }
    }

    fn message(&self, field: &str) -> String {
        match self {
            LayoutFault::DoesNotDivide {
                axis,
                size,
                of,
                of_size,
            } => format!(
                "'{axis}: {size}' splits each group of '{of}' further, and {size} does not \
                 divide '{of}: {of_size}' in '{field}'."
            ),
            LayoutFault::MoreRanksThanTheLayout {
                axis,
                size,
                of,
                devices,
            } => format!(
                "'{axis}: {size}' runs over the same devices as '{of}', and the layout in \
                 '{field}' fills only {devices}."
            ),
            LayoutFault::NestedOutside { axis, of } => format!(
                "'nesting' lists '{axis}' outside '{of}', and '{axis}' splits each group of \
                 '{of}', so it sits inside it."
            ),
            LayoutFault::NestingNamesNothing { axis } => {
                format!("'nesting' names '{axis}', which '{field}' does not split by.")
            }
        }
    }

    fn fix(&self) -> String {
        match self {
            LayoutFault::DoesNotDivide {
                axis, of, of_size, ..
            } => format!(
                "Make '{axis}' a size that divides {of_size} — for example `{axis}: {}` — or \
                 make '{of}' a multiple of it.",
                largest_divisor_below(*of_size)
            ),
            LayoutFault::MoreRanksThanTheLayout { axis, devices, .. } => {
                format!("Make '{axis}' at most {devices} — for example `{axis}: {devices}`.")
            }
            LayoutFault::NestedOutside { axis, of } => {
                format!("List '{of}' before '{axis}' in `nesting:`, outermost first.")
            }
            LayoutFault::NestingNamesNothing { axis } => {
                format!("Take '{axis}' out of `nesting:`, or add it to `parallel:` with its size.")
            }
        }
    }
}

fn largest_divisor_below(n: u64) -> u64 {
    (1..n).rev().find(|d| n.is_multiple_of(*d)).unwrap_or(1)
}

/// What a layout comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filled {
    /// How many devices the layout fills (saturating; a layout past counting
    /// fills `u64::MAX`).
    pub devices: u64,
    /// The axes that take devices of their own, in the order written.
    pub multiplying: Vec<String>,
    /// The axes that do not, each with the axis whose devices it uses.
    pub sharing: Vec<(String, Occupies)>,
    pub faults: Vec<LayoutFault>,
}

/// The devices a layout fills, under the engine's relations between its axes.
///
/// An axis with no relation, or whose `of` the layout does not split by,
/// multiplies. An axis `within` another splits each of its groups further
/// and adds no devices; its size must divide the other's. An axis on the
/// `same-ranks-as` another adds no devices; it may not be larger than the
/// layout. Where `nesting` is written (outermost first), an axis within
/// another is listed after it, and every axis it names is split by.
pub fn fill(
    parallel: &[(String, u64)],
    relation: &dyn Fn(&str) -> Occupies,
    nesting: &[String],
) -> Filled {
    let size = |axis: &str| parallel.iter().find(|(a, _)| a == axis).map(|(_, s)| *s);
    // An axis follows its `of` until it reaches one that multiplies; a loop of
    // relations multiplies, so a cycle cannot make devices vanish.
    let takes_own = |axis: &str| -> bool {
        let mut seen = BTreeSet::new();
        let mut at = axis.to_string();
        loop {
            if !seen.insert(at.clone()) {
                return true;
            }
            match relation(&at) {
                Occupies::Multiplies => return at == axis,
                Occupies::Within(of) | Occupies::SameRanksAs(of) => {
                    if size(&of).is_none() || of == at {
                        return at == axis;
                    }
                    at = of;
                }
            }
        }
    };
    let mut filled = Filled {
        devices: 1,
        multiplying: Vec::new(),
        sharing: Vec::new(),
        faults: Vec::new(),
    };
    for (axis, n) in parallel {
        if takes_own(axis) {
            filled.devices = filled.devices.saturating_mul(*n);
            filled.multiplying.push(axis.clone());
        } else {
            filled.sharing.push((axis.clone(), relation(axis)));
        }
    }
    for (axis, how) in &filled.sharing {
        let n = size(axis).unwrap_or(1);
        match how {
            Occupies::Within(of) => {
                let of_size = size(of).unwrap_or(1);
                if n == 0 || of_size % n != 0 {
                    filled.faults.push(LayoutFault::DoesNotDivide {
                        axis: axis.clone(),
                        size: n,
                        of: of.clone(),
                        of_size,
                    });
                }
            }
            Occupies::SameRanksAs(of) => {
                if n > filled.devices {
                    filled.faults.push(LayoutFault::MoreRanksThanTheLayout {
                        axis: axis.clone(),
                        size: n,
                        of: of.clone(),
                        devices: filled.devices,
                    });
                }
            }
            Occupies::Multiplies => {}
        }
    }
    if !nesting.is_empty() {
        for axis in nesting {
            if size(axis).is_none() {
                filled
                    .faults
                    .push(LayoutFault::NestingNamesNothing { axis: axis.clone() });
            }
        }
        let place = |a: &str| nesting.iter().position(|n| n == a);
        for (axis, how) in &filled.sharing {
            if let Occupies::Within(of) = how
                && let (Some(inner), Some(outer)) = (place(axis), place(of))
                && inner < outer
            {
                filled.faults.push(LayoutFault::NestedOutside {
                    axis: axis.clone(),
                    of: of.clone(),
                });
            }
        }
    }
    filled
}

/// The refusal of a layout that does not come to its unit's devices, in
/// docs/101 §8.1's words: `'parallel' multiplies to 4, and this unit has 2
/// devices.`
pub fn layout_message(field: &str, filled: &Filled, pods: u64, per_pod: u64) -> String {
    let devices = pods.saturating_mul(per_pod);
    let how = filled
        .sharing
        .iter()
        .map(|(axis, how)| match how {
            Occupies::Within(of) => format!("'{axis}' splits within '{of}'"),
            Occupies::SameRanksAs(of) => format!("'{axis}' uses the same devices as '{of}'"),
            Occupies::Multiplies => String::new(),
        })
        .collect::<Vec<_>>();
    let how = if how.is_empty() {
        String::new()
    } else {
        format!(" ({})", how.join("; "))
    };
    let unit = if pods > 1 {
        format!("{pods} × {per_pod} = {devices} devices")
    } else if devices == 1 {
        "1 device".to_string()
    } else {
        format!("{devices} devices")
    };
    format!(
        "'{field}' multiplies to {}{how}, and this unit has {unit}.",
        filled.devices
    )
}

/// The fix for [`layout_message`]: what to type to make the two agree.
pub fn layout_fix(parallel: &[(String, u64)], filled: &Filled, pods: u64, per_pod: u64) -> String {
    let devices = pods.saturating_mul(per_pod);
    let formula = if filled.multiplying.is_empty() {
        "the sizes of its ways of splitting".to_string()
    } else {
        filled.multiplying.join(" × ")
    };
    let mut suggestion = None;
    if let Some(last) = filled.multiplying.last() {
        let size = parallel
            .iter()
            .find(|(a, _)| a == last)
            .map(|(_, s)| *s)
            .unwrap_or(1);
        let others = filled.devices / size.max(1);
        if others > 0 && devices.is_multiple_of(others) {
            suggestion = Some(format!("`{last}: {}`", devices / others));
        }
    }
    if suggestion.is_none() && filled.devices.is_multiple_of(pods) {
        suggestion = Some(format!("`devices-per-pod: {}`", filled.devices / pods));
    }
    match suggestion {
        Some(s) => format!("Make 'devices-per-pod' × 'pods' equal {formula} — here, write {s}."),
        None => format!("Make 'devices-per-pod' × 'pods' equal {formula}."),
    }
}

fn layout_of(map: &Map) -> Vec<(String, u64)> {
    map.iter()
        .filter_map(|(k, e)| match e.node.value {
            Value::Int(n) if n >= 1 => Some((k.clone(), n as u64)),
            _ => None,
        })
        .collect()
}

fn layout_of_pool(cat: &Catalogue, pool_name: &str, pool: &Node, diags: &mut Diagnostics) {
    let Some(unit) = pool.get("unit") else {
        return;
    };
    let engine = pool.get("engine").and_then(text_of).unwrap_or_default();
    // A unit of several members holds the sum of their devices: a layout of
    // the whole unit is held to that sum, and each member's own layout to
    // the member's machines and devices (docs/102 §7.6).
    let (pods, per_pod) = if members(pool).is_empty() {
        unit_size(pool)
    } else {
        (1, unit_devices(pool))
    };
    let nesting = words(unit.get("nesting"));
    let mut layouts: Vec<(String, &Node, Vec<String>, u64, u64)> = Vec::new();
    if let Some(parallel) = unit.get("parallel") {
        layouts.push(("parallel".to_string(), parallel, nesting, pods, per_pod));
    }
    if let Some(modes) = unit.get("modes").and_then(Node::as_map) {
        for (mode, entry) in modes {
            if let Some(parallel) = entry.node.get("parallel") {
                layouts.push((format!("modes.{mode}.parallel"), parallel, Vec::new(), pods, per_pod));
            }
        }
    }
    for (member, node) in members(pool) {
        if let Some(parallel) = node.get("parallel") {
            let (pods, per_pod) = member_size(node);
            layouts.push((format!("members.{member}.parallel"), parallel, Vec::new(), pods, per_pod));
        }
    }
    for (field, node, nesting, pods, per_pod) in layouts {
        let Some(map) = node.as_map() else {
            continue;
        };
        let parallel = layout_of(map);
        if parallel.len() != map.len() {
            continue; // the schema has already refused a size that is not a whole number
        }
        let mut basis = Basis::Exact;
        let relation = |axis: &str| -> Occupies {
            match capability::lookup(cat, &engine, "parallel-axes", axis) {
                Lookup::Listed(token) => Occupies::of_token(token.node),
                Lookup::NotListed | Lookup::NoRecord => Occupies::Multiplies,
            }
        };
        for (axis, _) in &parallel {
            if let Lookup::Listed(token) = capability::lookup(cat, &engine, "parallel-axes", axis)
                && Occupies::of_token(token.node) != Occupies::Multiplies
                && token.basis != Basis::Exact
                && token.basis != Basis::Inherited
            {
                basis = token.basis;
            }
        }
        let filled = fill(&parallel, &relation, &nesting);
        let span = span_of(unit, &field).unwrap_or_else(|| node.span.clone());
        // A product past the largest count the schema reads is not a number
        // of devices anybody has: two of them saturating to one value would
        // otherwise read as equal.
        let unit_devices = pods.checked_mul(per_pod).filter(|n| *n <= COUNTABLE);
        if unit_devices.is_none() || filled.devices > COUNTABLE {
            let what = if unit_devices.is_none() {
                "'devices-per-pod' × 'pods'".to_string()
            } else {
                format!("'{field}'")
            };
            diags.push(Diagnostic::error(
                LAYOUT,
                span.clone(),
                format!(
                    "In pool '{pool_name}', {what} multiplies to more devices than can be \
                     counted (more than {COUNTABLE}), so no layout can be held to this unit."
                ),
                "Write the unit's real size: 'devices-per-pod' × 'pods' is the devices one \
                 member holds, and 'parallel' multiplies to the same number."
                    .to_string(),
            ));
            continue;
        }
        if filled.devices != pods.saturating_mul(per_pod) {
            diags.push(decided(
                basis,
                Diagnostic::error(
                    LAYOUT,
                    span.clone(),
                    format!(
                        "In pool '{pool_name}', {}",
                        layout_message(&field, &filled, pods, per_pod)
                    ),
                    layout_fix(&parallel, &filled, pods, per_pod),
                ),
            ));
        }
        for fault in &filled.faults {
            diags.push(decided(
                basis,
                Diagnostic::error(
                    LAYOUT,
                    span.clone(),
                    format!("In pool '{pool_name}', {}", fault.message(&field)),
                    fault.fix(),
                ),
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Devices by class or by facts (rule 6), and machines (rule 7)
// ---------------------------------------------------------------------------

/// Whether one class has what one line of `needs:` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Yes,
    No,
    /// What is asked for does not read: `memory: lots`.
    Unreadable,
}

/// `>= 80 GB` as `(">=", "80 GB")`; a bare value is `=`.
fn condition(text: &str) -> (&'static str, &str) {
    let text = text.trim();
    for op in [">=", "<=", "==", "!=", ">", "<", "="] {
        if let Some(rest) = text.strip_prefix(op) {
            let op = if op == "==" { "=" } else { op };
            return (op, rest.trim());
        }
    }
    ("=", text)
}

fn compared<T: PartialOrd>(have: T, op: &str, want: T) -> bool {
    match op {
        ">=" => have >= want,
        "<=" => have <= want,
        ">" => have > want,
        "<" => have < want,
        "!=" => have != want,
        _ => have == want,
    }
}

/// The fact `key` of a device class: its own `memory`, `host-memory`,
/// `kind`, `per-node` and `scale-up`, then anything under `facts:`.
fn fact_of(class: &Node, key: &str) -> Option<String> {
    match key {
        "memory" | "host-memory" | "kind" | "per-node" | "scale-up" => {
            class.get(key).and_then(text_of)
        }
        _ => class
            .get("facts")
            .and_then(|f| f.get(key))
            .and_then(text_of),
    }
}

/// Whether `class` has what `key: wanted` asks for. Memory is read as an
/// amount (`80 GB` and `74.5 GiB` compare as bytes); a number against a
/// number; anything else as written, for `=` and `!=` only.
pub fn holds(class: &Node, key: &str, wanted: &str) -> Holds {
    if !readable(key, wanted) {
        return Holds::Unreadable;
    }
    let (op, want) = condition(wanted);
    let have = fact_of(class, key);
    if key == "memory" || key == "host-memory" {
        let Some(want) = crate::hardware::bytes(want) else {
            return Holds::Unreadable;
        };
        return match have.as_deref().and_then(crate::hardware::bytes) {
            Some(have) if compared(have, op, want) => Holds::Yes,
            _ => Holds::No,
        };
    }
    if let Ok(want) = want.parse::<f64>() {
        return match have.as_deref().map(|h| h.parse::<f64>()) {
            Some(Ok(have)) if compared(have, op, want) => Holds::Yes,
            _ => Holds::No,
        };
    }
    if op != "=" && op != "!=" {
        return Holds::Unreadable;
    }
    match have {
        Some(have) if compared(have.as_str(), op, want) => Holds::Yes,
        _ => Holds::No,
    }
}

/// Whether `key: wanted` reads as something a class can be held to, whatever
/// the class: an amount of memory for `memory` and `host-memory`; a number,
/// or a value matched as written with `=` or `!=`, for anything else.
pub fn readable(key: &str, wanted: &str) -> bool {
    let (op, want) = condition(wanted);
    if want.is_empty() {
        return false;
    }
    if key == "memory" || key == "host-memory" {
        return crate::hardware::bytes(want).is_some();
    }
    want.parse::<f64>().is_ok() || op == "=" || op == "!="
}

/// One device line of a pool, with the cluster's classes that answer it.
pub(crate) struct Ask<'a> {
    pub line: Option<&'a Node>,
    pub classes: Vec<(&'a str, &'a Node)>,
    /// The share of one device each member takes; one when not written.
    pub share: f64,
}

/// The classes of `cluster` that answer each of the pool's device lines: the
/// class it names, if the cluster has it and it has what `needs:` asks; or
/// every class that has what `needs:` asks. A pool that asks for no device
/// in particular may run on any class.
pub(crate) fn asks<'a>(cluster: &'a Node, pool: &'a Node) -> Vec<Ask<'a>> {
    let classes: Vec<(&str, &Node)> = cluster
        .get("devices")
        .and_then(Node::as_map)
        .map(|m| m.iter().map(|(k, e)| (k.as_str(), &e.node)).collect())
        .unwrap_or_default();
    let lines = pool
        .get("runs-on")
        .and_then(|r| r.get("devices"))
        .and_then(Node::as_list)
        .unwrap_or(&[]);
    if lines.is_empty() {
        return vec![Ask {
            line: None,
            classes,
            share: 1.0,
        }];
    }
    lines
        .iter()
        .map(|line| {
            let named = line.get("class").and_then(text_of);
            let needs: Vec<(String, String)> = line
                .get("needs")
                .and_then(Node::as_map)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, e)| text_of(&e.node).map(|v| (k.clone(), v)))
                        .collect()
                })
                .unwrap_or_default();
            let answering = classes
                .iter()
                .filter(|(name, _)| named.as_deref().is_none_or(|n| n == *name))
                .filter(|(_, class)| needs.iter().all(|(k, v)| holds(class, k, v) == Holds::Yes))
                .copied()
                .collect();
            Ask {
                line: Some(line),
                classes: answering,
                share: number(line.get("share")).unwrap_or(1.0),
            }
        })
        .collect()
}

/// Whether the pool runs members on several kinds of device at once.
pub(crate) fn is_mix(pool: &Node) -> bool {
    match pool
        .get("runs-on")
        .and_then(|r| r.get("alternatives"))
        .and_then(text_of)
        .as_deref()
    {
        Some("mix") => true,
        Some("first-that-fits") | Some(_) | None => false,
    }
}

fn quota_word(line: &Node) -> &'static str {
    match line.get("quota").and_then(text_of).as_deref() {
        Some("on-demand") => "on-demand ",
        Some("spot") => "spot ",
        Some("reserved") => "reserved ",
        _ => "",
    }
}

fn class_names(cluster: &Node) -> Vec<String> {
    cluster
        .get("devices")
        .and_then(Node::as_map)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

fn devices_of_pool(cluster: &Cluster, pool_name: &str, pool: &Node, diags: &mut Diagnostics) {
    let names = class_names(cluster.node);
    let mut answered = Vec::new();
    for ask in asks(cluster.node, pool) {
        let Some(line) = ask.line else {
            answered.extend(ask.classes);
            continue;
        };
        let quota = quota_word(line);
        let named = line.get("class").and_then(text_of);
        // A request that names no class and asks for no fact asks for nothing.
        let asks_nothing = named.is_none()
            && line.get("needs").and_then(Node::as_map).is_none_or(|m| m.is_empty());
        if asks_nothing {
            diags.push(Diagnostic::error(
                DEVICE,
                span_of(line, "needs").unwrap_or_else(|| line.span.clone()),
                format!(
                    "Pool '{pool_name}' asks for a device and says nothing of which: no `class:` \
                     and no fact under `needs:`."
                ),
                "Name a class of the cluster (`class: gpu-80g`), or ask for what the device must \
                 have (`needs: {memory: \">= 80 GB\"}`)."
                    .to_string(),
            ));
            continue;
        }
        if let Some(class) = &named
            && !names.contains(class)
        {
            diags.push(Diagnostic::error(
                DEVICE,
                span_of(line, "class").unwrap_or_else(|| line.span.clone()),
                format!(
                    "Pool '{pool_name}' asks for {quota}'{class}' devices, and cluster '{}' \
                         has no such class; its classes are {}.",
                    cluster.name,
                    listed(&names)
                ),
                format!(
                    "Write one of its classes (`class: {}`), or ask for what the device \
                         must have instead (`needs: {{memory: \">= 80 GB\"}}`).",
                    names.first().map_or("…", String::as_str)
                ),
            ));
            continue;
        }
        if let Some(needs) = line.get("needs").and_then(Node::as_map) {
            let mut unreadable = false;
            for (key, entry) in needs {
                let Some(wanted) = text_of(&entry.node) else {
                    continue;
                };
                if !readable(key, &wanted) {
                    unreadable = true;
                    diags.push(Diagnostic::error(
                        DEVICE,
                        entry.key_span.clone(),
                        format!(
                            "Pool '{pool_name}' asks for devices with '{key}: {wanted}', which \
                             does not read as something a device class can be held to."
                        ),
                        "Write a comparison and a value — `memory: \">= 80 GB\"`, \
                         `scale-up: \">= 8\"` — or a value to match as written, `kind: gpu`."
                            .to_string(),
                    ));
                }
            }
            if ask.classes.is_empty() && !unreadable {
                let asked: Vec<String> = needs
                    .iter()
                    .filter_map(|(k, e)| text_of(&e.node).map(|v| format!("{k} {v}")))
                    .collect();
                let within = named
                    .as_deref()
                    .map(|c| format!("class '{c}' of "))
                    .unwrap_or_default();
                diags.push(Diagnostic::error(
                    DEVICE,
                    span_of(line, "needs").unwrap_or_else(|| line.span.clone()),
                    format!(
                        "Pool '{pool_name}' asks for {quota}devices with {}, and no {within}\
                         cluster '{}' has that; its classes are {}.",
                        asked.join(", "),
                        cluster.name,
                        listed(&names)
                    ),
                    "Ask for what a class of the cluster has, or run the deployment on a \
                     cluster whose devices have it."
                        .to_string(),
                ));
            }
        }
        answered.extend(ask.classes);
    }
    // The devices on each machine are written once: a request's `count:`
    // beside the unit's `devices-per-pod:` is the same fact twice.
    let written = pool
        .get("unit")
        .and_then(|u| u.get("devices-per-pod"))
        .and_then(|n| whole(Some(n)));
    if let Some(per_pod) = written {
        for line in pool
            .get("runs-on")
            .and_then(|r| r.get("devices"))
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
        {
            let Some(count) = whole(line.get("count")) else {
                continue;
            };
            if count == per_pod {
                continue;
            }
            diags.push(Diagnostic::error(
                DEVICE,
                span_of(line, "count").unwrap_or_else(|| line.span.clone()),
                format!(
                    "Pool '{pool_name}' asks for {count} of these devices, and its unit puts \
                     {per_pod} on each machine (`devices-per-pod: {per_pod}`). How many devices \
                     a member has on a machine is written once."
                ),
                format!(
                    "Take `count:` out of the device request — the unit says it — or make it \
                     {per_pod}."
                ),
            ));
        }
    }
    // A member's devices on one machine have to be on one machine.
    let (_, per_pod) = unit_size(pool);
    let too_small: Vec<(&str, i64)> = answered
        .iter()
        .filter_map(|(name, class)| {
            whole(class.get("per-node"))
                // Below one is no count of devices; its own line is refused.
                .filter(|n| *n >= 1 && (*n as u64) < per_pod)
                .map(|n| (*name, n))
        })
        .collect();
    let blocked = if is_mix(pool) {
        !too_small.is_empty()
    } else {
        !answered.is_empty() && too_small.len() == answered.len()
    };
    if blocked {
        let (class, per_node) = too_small[0];
        let pods_needed = per_pod.div_ceil(per_node as u64);
        // Where the count of devices on a machine was written: the unit's
        // `devices-per-pod`, else the device request's `count`.
        let first_count = pool
            .get("runs-on")
            .and_then(|r| r.get("devices"))
            .and_then(Node::as_list)
            .and_then(|l| l.first())
            .and_then(|d| span_of(d, "count"));
        let span = pool
            .get("unit")
            .and_then(|u| span_of(u, "devices-per-pod"))
            .or(first_count)
            .unwrap_or_else(|| pool.span.clone());
        diags.push(Diagnostic::error(
            DEVICE,
            span,
            format!(
                "Pool '{pool_name}' puts {per_pod} devices on each machine, and a '{class}' \
                 machine has {per_node}."
            ),
            format!(
                "Spread each member over more machines — `pods: {pods_needed}, \
                 devices-per-pod: {}` — and say what keeps them together \
                 (`runs-on: {{keep-together: {{level: rack, mode: pack}}}}`).",
                per_pod.div_ceil(pods_needed)
            ),
        ));
    }
}

/// The levels of a cluster, each with the levels one of it contains.
fn levels(cluster: &Node) -> BTreeMap<String, Vec<String>> {
    cluster
        .get("levels")
        .and_then(Node::as_map)
        .map(|m| {
            m.iter()
                .map(|(k, e)| (k.clone(), words(e.node.get("contains"))))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether one instance of `level` holds more than one machine: it is not
/// the machine itself, and it contains `node` through `contains:`.
pub fn holds_machines(levels: &BTreeMap<String, Vec<String>>, level: &str) -> bool {
    if level == NODE {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut todo = vec![level.to_string()];
    while let Some(at) = todo.pop() {
        if !seen.insert(at.clone()) {
            continue;
        }
        for inner in levels.get(&at).into_iter().flatten() {
            if inner == NODE {
                return true;
            }
            todo.push(inner.clone());
        }
    }
    false
}

/// How often a unit's devices wait for each other, in words.
fn in_step_words(unit: &Node) -> &'static str {
    match unit.get("in-step").and_then(text_of).as_deref() {
        Some("none") => "never wait for each other",
        Some("request") => "wait for each other once a request",
        Some("stage") => "wait for each other once a stage",
        Some("step") => "wait for each other every step",
        Some("layer") => "wait for each other every layer",
        Some("sublayer") => "wait for each other several times a layer",
        Some("async") => "pass work on without waiting in step",
        Some("static") => "run a fixed plan between them",
        _ => "work as one",
    }
}

/// What goes down with one failed device, in words.
fn fails_as_words(unit: &Node) -> &'static str {
    match unit.get("fails-as").and_then(text_of).as_deref() {
        Some("rank") => "one failed device takes down only itself",
        Some("pod") => "one failed device takes down its machine's share",
        Some("unit") => "one failed device takes down the whole unit",
        _ => "one failed device can take down the unit",
    }
}

fn across_nodes(cluster: &Cluster, pool_name: &str, pool: &Node, diags: &mut Diagnostics) {
    let levels = levels(cluster.node);
    let level_names: Vec<&String> = levels.keys().collect();
    let placement = pool.get("runs-on");
    if let Some(spread) = placement.and_then(|p| p.get("spread-over"))
        && let Some(level) = text_of(spread)
        && !levels.contains_key(&level)
    {
        diags.push(Diagnostic::error(
            NAME,
            span_of(placement.unwrap_or(pool), "spread-over")
                .unwrap_or_else(|| spread.span.clone()),
            format!(
                "Pool '{pool_name}' is spread over '{level}', and cluster '{}' has no \
                         level of that name; its levels are {}.",
                cluster.name,
                listed(&level_names)
            ),
            format!(
                "Write one of its levels — `spread-over: {}`.",
                level_names.first().map_or("…", |s| s.as_str())
            ),
        ));
    }
    let Some(unit) = pool.get("unit") else {
        return;
    };
    let (pods, _) = unit_size(pool);
    let together = placement.and_then(|p| p.get("keep-together"));
    let level = together.and_then(|t| t.get("level")).and_then(text_of);
    if let (Some(together), Some(level)) = (together, &level)
        && !levels.contains_key(level)
    {
        diags.push(Diagnostic::error(
            NAME,
            span_of(together, "level").unwrap_or_else(|| together.span.clone()),
            format!(
                "Pool '{pool_name}' is kept together at '{level}', and cluster '{}' has \
                     no level of that name; its levels are {}.",
                cluster.name,
                listed(&level_names)
            ),
            format!(
                "Write one of its levels — `level: {}`.",
                level_names.first().map_or("…", |s| s.as_str())
            ),
        ));
        return;
    }
    if pods <= 1 {
        return;
    }
    let holding: Vec<&String> = levels
        .keys()
        .filter(|l| holds_machines(&levels, l))
        .collect();
    // A level to suggest, when the cluster has one that holds machines.
    let suggest = holding.first().map(|s| s.as_str());
    let keep_together = |mode: &str| match suggest {
        Some(level) => format!(
            "Say which level of the cluster a member's machines share — `runs-on: \
             {{keep-together: {{level: {level}, mode: {mode}}}}}`."
        ),
        None => format!(
            "No level of cluster '{}' contains machines ('{NODE}'), so nothing can keep a member \
             that spans them together: give the cluster a level that contains '{NODE}' \
             (`rack: {{contains: [{NODE}]}}`), or keep each member on one machine (`pods: 1`).",
            cluster.name
        ),
    };
    let mode = together
        .and_then(|t| t.get("mode"))
        .and_then(text_of)
        .map(|m| match m.as_str() {
            "pack" => "pack",
            "spread" => "spread",
            "exclusive" => "exclusive",
            _ => "pack",
        })
        .unwrap_or("pack");
    let pods_span = span_of(unit, "pods").unwrap_or_else(|| unit.span.clone());
    match (together, level) {
        (None, _) | (Some(_), None) => diags.push(Diagnostic::error(
            ACROSS,
            pods_span,
            format!(
                "Each member of pool '{pool_name}' spans {pods} machines, and nothing keeps \
                 them together: its devices {}, and {}, across whatever joins the machines.",
                in_step_words(unit),
                fails_as_words(unit)
            ),
            keep_together(mode),
        )),
        (Some(together), Some(level)) => {
            if !holds_machines(&levels, &level) {
                let why = if level == NODE {
                    format!("'{level}' is one machine")
                } else {
                    format!("one '{level}' does not hold machines (it contains no '{NODE}')")
                };
                diags.push(Diagnostic::error(
                    ACROSS,
                    span_of(together, "level").unwrap_or_else(|| together.span.clone()),
                    format!(
                        "Each member of pool '{pool_name}' spans {pods} machines and is kept \
                         together at '{level}', and {why} in cluster '{}'.",
                        cluster.name
                    ),
                    match suggest {
                        Some(level) => format!(
                            "Keep it together at a level that contains machines — `level: \
                             {level}`."
                        ),
                        None => keep_together(mode),
                    },
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Shares of one device (rule 13)
// ---------------------------------------------------------------------------

/// One pool, as the share rule reads it.
#[derive(Debug, Clone)]
pub struct Sharer {
    pub name: String,
    /// `runs-on.sharing`, where written.
    pub sharing: Option<String>,
    /// The largest share of one device any of its device lines takes; one
    /// when none is written.
    pub share: f64,
    /// `runs-on.shares-devices-with`.
    pub with: Vec<String>,
}

/// What is wrong with how devices are shared.
#[derive(Debug, Clone, PartialEq)]
pub enum ShareFault {
    /// A `sharing` the cluster does not list.
    NotAllowed { pool: String, sharing: String },
    /// A share at or below nothing, or above one device.
    NotAFraction { pool: String, share: f64 },
    /// A share of a device on a pool that shares its devices with nothing.
    ShareOfAnExclusiveDevice { pool: String, share: f64 },
    /// Pools that share devices, one of which says it shares with nothing.
    SharedYetExclusive { pool: String, with: Vec<String> },
    /// Pools that share devices and together take more than all of one.
    Over {
        pools: Vec<String>,
        shares: Vec<f64>,
    },
}

impl ShareFault {
    /// The word a row of `spec/serving-fit.yaml` uses for it.
    pub fn word(&self) -> &'static str {
        match self {
            ShareFault::NotAllowed { .. } => "not-allowed",
            ShareFault::NotAFraction { .. } => "not-a-fraction",
            ShareFault::ShareOfAnExclusiveDevice { .. } => "share-of-an-exclusive-device",
            ShareFault::SharedYetExclusive { .. } => "shared-yet-exclusive",
            ShareFault::Over { .. } => "over",
        }
    }

    /// Which pool the refusal is written at.
    pub fn pool(&self) -> &str {
        match self {
            ShareFault::NotAllowed { pool, .. }
            | ShareFault::NotAFraction { pool, .. }
            | ShareFault::ShareOfAnExclusiveDevice { pool, .. }
            | ShareFault::SharedYetExclusive { pool, .. } => pool,
            ShareFault::Over { pools, .. } => &pools[0],
        }
    }

    pub fn message(&self, cluster: &str, allowed: &[String]) -> String {
        match self {
            ShareFault::NotAllowed { pool, sharing } => format!(
                "Pool '{pool}' shares its devices by '{sharing}', and cluster '{cluster}' \
                 lets a device be shared only by {}.",
                listed(allowed)
            ),
            ShareFault::NotAFraction { pool, share } => format!(
                "Pool '{pool}' takes {} of a device, and a share is more than nothing and at \
                 most the whole device.",
                shown(*share)
            ),
            ShareFault::ShareOfAnExclusiveDevice { pool, share } => format!(
                "Pool '{pool}' takes {} of a device, and shares its devices with nothing \
                 (`sharing: exclusive`), so the rest of the device sits idle.",
                shown(*share)
            ),
            ShareFault::SharedYetExclusive { pool, with } => format!(
                "Pool '{pool}' shares its devices with {}, and says it shares them with \
                 nothing (`sharing: exclusive`).",
                listed(with)
            ),
            ShareFault::Over { pools, shares } => format!(
                "Pools {} share their devices and take {} = {} of each, which is more than \
                 all of it.",
                listed(pools),
                shares
                    .iter()
                    .map(|s| shown(*s))
                    .collect::<Vec<_>>()
                    .join(" + "),
                shown(shares.iter().sum())
            ),
        }
    }

    pub fn fix(&self, allowed: &[String]) -> String {
        match self {
            ShareFault::NotAllowed { .. } => format!(
                "Write a way the cluster allows (`sharing: {}`), or give the pool devices of \
                 its own.",
                allowed.first().map_or("exclusive", String::as_str)
            ),
            ShareFault::NotAFraction { .. } => {
                "Write a fraction above 0 and at most 1 — `share: 0.5`.".to_string()
            }
            ShareFault::ShareOfAnExclusiveDevice { .. } => {
                "Say how the device is shared — `sharing: fraction` — or take the whole device."
                    .to_string()
            }
            ShareFault::SharedYetExclusive { .. } => {
                "Say how the device is shared — `sharing: fraction` — or stop sharing it."
                    .to_string()
            }
            ShareFault::Over { pools, shares } => {
                let rest: f64 = shares[..shares.len() - 1].iter().sum();
                let last = pools.last().map_or("", String::as_str);
                if rest < 1.0 {
                    format!(
                        "Make the shares add up to at most 1 — here, `share: {}` on '{last}'.",
                        shown(1.0 - rest)
                    )
                } else {
                    "Make the shares add up to at most 1, or stop sharing the devices.".to_string()
                }
            }
        }
    }
}

/// Everything wrong with how a deployment's pools share devices, given the
/// ways its cluster `allows` (a cluster that lists none allows `exclusive`
/// alone). Pools that name each other in `shares-devices-with`, directly or
/// through a third, sit on one device, so their shares add up.
pub fn share_faults(pools: &[Sharer], allows: &[String]) -> Vec<ShareFault> {
    let allows: Vec<String> = if allows.is_empty() {
        vec!["exclusive".to_string()]
    } else {
        allows.to_vec()
    };
    fn mode(p: &Sharer) -> &str {
        match p.sharing.as_deref() {
            Some("fraction") => "fraction",
            Some("time-slice") => "time-slice",
            Some("device-partition") => "device-partition",
            Some(other) => other,
            None => "exclusive",
        }
    }
    let mut faults = Vec::new();
    for p in pools {
        if let Some(s) = &p.sharing
            && !allows.contains(s)
        {
            faults.push(ShareFault::NotAllowed {
                pool: p.name.clone(),
                sharing: s.clone(),
            });
            continue;
        }
        if !(p.share > 0.0 && p.share <= 1.0 + 1e-9) {
            faults.push(ShareFault::NotAFraction {
                pool: p.name.clone(),
                share: p.share,
            });
            continue;
        }
        if p.share < 1.0 - 1e-9 && mode(p) == "exclusive" {
            faults.push(ShareFault::ShareOfAnExclusiveDevice {
                pool: p.name.clone(),
                share: p.share,
            });
        }
    }
    // Pools on one device: the groups `shares-devices-with` joins.
    let index: BTreeMap<&str, usize> = pools
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    let mut group: Vec<usize> = (0..pools.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for (i, p) in pools.iter().enumerate() {
        for other in &p.with {
            if let Some(&j) = index.get(other.as_str()) {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..pools.len() {
        let r = root(&mut group, i);
        groups.entry(r).or_default().push(i);
    }
    for members in groups.values().filter(|m| m.len() > 1) {
        let already = |name: &str| faults.iter().any(|f: &ShareFault| f.pool() == name);
        if members.iter().any(|&i| already(&pools[i].name)) {
            continue;
        }
        if let Some(&i) = members.iter().find(|&&i| mode(&pools[i]) == "exclusive") {
            faults.push(ShareFault::SharedYetExclusive {
                pool: pools[i].name.clone(),
                with: members
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| pools[j].name.clone())
                    .collect(),
            });
            continue;
        }
        let shares: Vec<f64> = members.iter().map(|&i| pools[i].share).collect();
        if shares.iter().sum::<f64>() > 1.0 + 1e-9 {
            faults.push(ShareFault::Over {
                pools: members.iter().map(|&i| pools[i].name.clone()).collect(),
                shares,
            });
        }
    }
    faults
}

fn shares(cluster: &Cluster, deployment: &Node, diags: &mut Diagnostics) {
    let pools = pools(deployment);
    let sharers: Vec<Sharer> = pools
        .iter()
        .map(|(name, pool)| {
            let placement = pool.get("runs-on");
            let share = placement
                .and_then(|p| p.get("devices"))
                .and_then(Node::as_list)
                .into_iter()
                .flatten()
                .filter_map(|d| number(d.get("share")))
                .fold(None, |most: Option<f64>, s| {
                    Some(most.map_or(s, |m| m.max(s)))
                })
                .unwrap_or(1.0);
            Sharer {
                name: name.to_string(),
                sharing: placement.and_then(|p| p.get("sharing")).and_then(text_of),
                share,
                with: words(placement.and_then(|p| p.get("shares-devices-with"))),
            }
        })
        .collect();
    // A pool shares its devices with others; naming itself says nothing.
    for (name, pool) in &pools {
        let Some(with) = pool.get("runs-on").and_then(|r| r.get("shares-devices-with")) else {
            continue;
        };
        if !words(Some(with)).iter().any(|w| w == name) {
            continue;
        }
        let placement = pool.get("runs-on").unwrap_or(pool);
        diags.push(Diagnostic::error(
            SHARES,
            span_of(placement, "shares-devices-with").unwrap_or_else(|| with.span.clone()),
            format!(
                "Pool '{name}' says it shares its devices with itself. `shares-devices-with` \
                 names the other pools on the same devices."
            ),
            format!("Take '{name}' out of its own `shares-devices-with:`."),
        ));
    }
    let allows = words(cluster.node.get("sharing"));
    let shown_allows = if allows.is_empty() {
        vec!["exclusive".to_string()]
    } else {
        allows.clone()
    };
    for fault in share_faults(&sharers, &allows) {
        let Some((_, pool)) = pools.iter().find(|(n, _)| *n == fault.pool()) else {
            continue;
        };
        let placement = pool.get("runs-on").unwrap_or(pool);
        let key = match &fault {
            ShareFault::NotAllowed { .. } | ShareFault::ShareOfAnExclusiveDevice { .. } => {
                "sharing"
            }
            ShareFault::NotAFraction { .. } => "devices",
            ShareFault::SharedYetExclusive { .. } | ShareFault::Over { .. } => {
                "shares-devices-with"
            }
        };
        let span = span_of(placement, key)
            .or_else(|| span_of(placement, "devices"))
            .unwrap_or_else(|| placement.span.clone());
        diags.push(Diagnostic::error(
            SHARES,
            span,
            fault.message(cluster.name, &shown_allows),
            fault.fix(&shown_allows),
        ));
    }
}

// ---------------------------------------------------------------------------
// Replica bounds (rule 7)
// ---------------------------------------------------------------------------

/// One pool's count, as the replica rule reads it.
#[derive(Debug, Clone)]
pub struct Count {
    /// `at-least`, where written.
    pub at_least: Option<u64>,
    /// `at-most`, where written.
    pub at_most: Option<u64>,
    /// Whether the pool has a line under `replicas.pools` at all. A pool with
    /// none runs exactly one member.
    pub listed: bool,
    /// Devices one member takes (a share of a device counts as that share).
    pub devices: f64,
}

/// `of / to` kept between two numbers.
#[derive(Debug, Clone)]
pub struct Ratio {
    pub of: String,
    pub to: String,
    pub at_least: Option<f64>,
    pub at_most: Option<f64>,
}

/// One bound as written, so a conflict can name it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bound {
    AtLeast(String),
    AtMost(String),
    /// A pool with no line under `replicas.pools`, which runs one member.
    One(String),
    /// The `ratio` line at this index, and its lower or upper end.
    RatioAtLeast(usize),
    RatioAtMost(usize),
    DevicesAtMost,
}

impl Bound {
    /// The spelling a row of `spec/serving-fit.yaml` uses: `readers.at-most`,
    /// `ratio.0.at-least`, `devices-at-most`.
    pub fn key(&self) -> String {
        match self {
            Bound::AtLeast(p) => format!("{p}.at-least"),
            Bound::AtMost(p) => format!("{p}.at-most"),
            Bound::One(p) => format!("{p}.one"),
            Bound::RatioAtLeast(i) => format!("ratio.{i}.at-least"),
            Bound::RatioAtMost(i) => format!("ratio.{i}.at-most"),
            Bound::DevicesAtMost => "devices-at-most".to_string(),
        }
    }
}

/// The whole-number bounds every pool's count is held to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Solved {
    /// They can all hold; each pool's count lies in `(least, most)`, `most`
    /// being `None` where nothing bounds it.
    Holds(BTreeMap<String, (u64, Option<u64>)>),
    /// They cannot, and these are the bounds that conflict.
    Conflict(BTreeSet<Bound>),
}

/// A count past which a pool's least count is taken to grow without end:
/// lower bounds that keep rising mean no whole number meets them all. It is
/// above every count an author can write (an integer field reads as a signed
/// 64-bit whole number, so at most 2^63 − 1), so a written bound is never
/// mistaken for one that grows without end. Every count is a whole number
/// here and every product of a count is taken exactly ([`Proportion`]), so a
/// bound above 2^53 — where a double can no longer tell one count from the
/// next — is held exactly as written (phases 3-4, S8).
const ENDLESS: u64 = 1 << 63;

/// The most decimal places a proportion is read to. A ratio or a share of a
/// device is written with a handful; past eighteen the figure is cut, which
/// keeps every product inside 128 bits.
const PLACES: u32 = 18;

/// A ratio or a number of devices, held exactly as the decimal it was
/// written as — `0.25` is a quarter, not the double nearest it — so `0.1 × 10`
/// is one member and not two, and a count above 2^53 multiplies without
/// losing a member. Every product is a whole-number division in 128 bits,
/// saturating where it would overflow (a product that large is past every
/// count anyway).
///
/// Mutation, measured: taking `ceil_times` as the double product it
/// replaced (`(num / den × n as f64).ceil()`) fails
/// `a_count_above_two_to_the_fifty_three_multiplies_exactly`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proportion {
    num: u128,
    den: u128,
}

impl Proportion {
    /// The decimal a figure is shortest written as (what a reader wrote:
    /// `0.25`, `4`), cut at [`PLACES`]. A figure below zero, or not a
    /// figure, is zero.
    pub fn of(x: f64) -> Proportion {
        if !x.is_finite() || x <= 0.0 {
            return Proportion { num: 0, den: 1 };
        }
        let text = format!("{x}");
        let (whole, frac) = text.split_once('.').unwrap_or((text.as_str(), ""));
        let frac = &frac[..frac.len().min(PLACES as usize)];
        let mut num: u128 = 0;
        for d in whole.bytes().chain(frac.bytes()) {
            num = num.saturating_mul(10).saturating_add(u128::from(d.saturating_sub(b'0')));
        }
        Proportion {
            num,
            den: 10u128.pow(frac.len() as u32),
        }
    }

    /// A figure's digits as they are written, before the point and after it,
    /// zeroes at the end left off. One of more digits than can be held is the
    /// decimal of the double nearest it.
    pub(crate) fn read(whole: &str, fraction: &str) -> Proportion {
        let fraction = fraction.trim_end_matches('0');
        let held = |digits: &str| digits.parse::<u128>().ok();
        let exact = (fraction.len() <= PLACES as usize)
            .then(|| held(&format!("{whole}{fraction}")))
            .flatten();
        match exact {
            Some(num) => Proportion { num, den: 10u128.pow(fraction.len() as u32) },
            None => Proportion::of(format!("{whole}.{fraction}0").parse().unwrap_or(0.0)),
        }
    }

    /// self × n, exactly.
    pub(crate) fn times(self, n: u64) -> Proportion {
        Proportion { num: self.num.saturating_mul(u128::from(n)), den: self.den }
    }

    /// self × `n` ÷ `over` to the nearest whole number, a half going up;
    /// `over` is above zero.
    pub fn nearest_times(self, n: u64, over: u64) -> u64 {
        let den = self.den.saturating_mul(u128::from(over));
        let top = self.num.saturating_mul(u128::from(n)).saturating_mul(2);
        Self::saturate(top.saturating_add(den) / den.saturating_mul(2))
    }

    /// A whole number, as a proportion.
    pub fn whole(n: u64) -> Proportion {
        Proportion { num: u128::from(n), den: 1 }
    }

    pub fn is_zero(self) -> bool {
        self.num == 0
    }

    fn saturate(x: u128) -> u64 {
        u64::try_from(x).unwrap_or(u64::MAX)
    }

    /// ⌊self × by × n⌋, taken exactly and rounded once; `None` when the two
    /// are written to so many places that the product cannot be held.
    pub fn floor_times_both(self, by: Proportion, n: u64) -> Option<u64> {
        let top = self.num.checked_mul(by.num)?.checked_mul(u128::from(n))?;
        Some(Self::saturate(top / self.den.checked_mul(by.den)?))
    }

    /// ⌈self × n⌉.
    pub fn ceil_times(self, n: u64) -> u64 {
        let top = self.num.saturating_mul(u128::from(n));
        Self::saturate(top.div_ceil(self.den))
    }

    /// ⌊self × n⌋.
    pub fn floor_times(self, n: u64) -> u64 {
        Self::saturate(self.num.saturating_mul(u128::from(n)) / self.den)
    }

    /// ⌈n ÷ self⌉; `None` for a proportion of zero.
    pub fn ceil_over(self, n: u64) -> Option<u64> {
        (self.num > 0).then(|| Self::saturate(u128::from(n).saturating_mul(self.den).div_ceil(self.num)))
    }

    /// ⌊n ÷ self⌋; `None` for a proportion of zero.
    pub fn floor_over(self, n: u64) -> Option<u64> {
        (self.num > 0).then(|| Self::saturate(u128::from(n).saturating_mul(self.den) / self.num))
    }

    /// The numerator over the denominator `10^places` (`places` at least
    /// this one's own), for summing proportions exactly.
    fn scaled_to(self, places: u32) -> u128 {
        let own = self.den.ilog10();
        self.num.saturating_mul(10u128.pow(places.saturating_sub(own)))
    }

    fn places(self) -> u32 {
        self.den.ilog10()
    }
}

#[cfg(test)]
mod proportion_tests {
    use super::*;

    #[test]
    fn a_proportion_is_its_decimal() {
        assert_eq!(Proportion::of(0.1).ceil_times(10), 1, "a tenth of ten is one member");
        assert_eq!(Proportion::of(0.25).ceil_times(9), 3);
        assert_eq!(Proportion::of(0.25).floor_times(9), 2);
        assert_eq!(Proportion::of(0.6).floor_over(3), Some(5));
        assert_eq!(Proportion::of(0.4).ceil_over(2), Some(5));
        assert_eq!(Proportion::of(0.0).ceil_over(2), None);
        assert_eq!(Proportion::of(-1.0), Proportion::of(0.0));
    }

    /// Above 2^53 a double cannot tell one count from the next; a
    /// proportion multiplies the count as the whole number it is.
    #[test]
    fn a_count_above_two_to_the_fifty_three_multiplies_exactly() {
        let n: u64 = (1 << 53) + 1;
        assert_eq!(Proportion::of(1.0).ceil_times(n), n);
        assert_eq!(Proportion::of(1.0).floor_times(n), n);
        assert_eq!(Proportion::of(1.0).floor_over(n), Some(n));
        assert_eq!(Proportion::whole(2).ceil_times(n), 2 * n);
        assert_eq!(Proportion::of(0.5).ceil_times(n), n / 2 + 1);
    }
}

/// How many times the solver goes over the ratios before it says the bounds do
/// not settle. Every port has the same number, so every port says the same.
pub const PASSES: u32 = 10_000;

/// Narrow every pool's count to the least fixed point of its bounds, its
/// ratios and the deployment's device ceiling, over whole numbers.
///
/// Each step only raises a least count or lowers a most count, and each
/// carries the bounds that produced it, so a conflict names them. Two ratios
/// that are nearly each other's opposite (`1.5` one way, `0.6666666667` the
/// other) raise the counts by one a pass, for as long as there are numbers, so
/// the walk is held to [`PASSES`]: bounds that have not settled by then are a
/// conflict of the bounds still moving a count, in every port alike.
pub fn solve(
    counts: &BTreeMap<String, Count>,
    ratios: &[Ratio],
    devices_at_most: Option<u64>,
) -> Solved {
    let mut lo: BTreeMap<String, (u64, BTreeSet<Bound>)> = BTreeMap::new();
    let mut hi: BTreeMap<String, (Option<u64>, BTreeSet<Bound>)> = BTreeMap::new();
    for (pool, c) in counts {
        if c.listed {
            let least = c.at_least.unwrap_or(1);
            // A least count left out is one, and is named as written.
            lo.insert(
                pool.clone(),
                (least, BTreeSet::from([Bound::AtLeast(pool.clone())])),
            );
            let why = c
                .at_most
                .map(|_| BTreeSet::from([Bound::AtMost(pool.clone())]))
                .unwrap_or_default();
            hi.insert(pool.clone(), (c.at_most, why));
        } else {
            let why = BTreeSet::from([Bound::One(pool.clone())]);
            lo.insert(pool.clone(), (1, why.clone()));
            hi.insert(pool.clone(), (Some(1), why));
        }
    }
    let conflict = |lo: &BTreeMap<String, (u64, BTreeSet<Bound>)>,
                    hi: &BTreeMap<String, (Option<u64>, BTreeSet<Bound>)>|
     -> Option<BTreeSet<Bound>> {
        for (pool, (least, why)) in lo {
            if let Some((Some(most), why_most)) = hi.get(pool)
                && least > most
            {
                return Some(why.union(why_most).cloned().collect());
            }
            if *least >= ENDLESS {
                return Some(why.clone());
            }
        }
        None
    };
    for pass in 1.. {
        if let Some(why) = conflict(&lo, &hi) {
            return Solved::Conflict(why);
        }
        let before = (pass == PASSES).then(|| (lo.clone(), hi.clone()));
        let mut changed = false;
        let raise = |lo: &mut BTreeMap<String, (u64, BTreeSet<Bound>)>,
                     pool: &str,
                     to: u64,
                     why: BTreeSet<Bound>| {
            if let Some(entry) = lo.get_mut(pool)
                && to > entry.0
            {
                *entry = (to.min(ENDLESS), why);
                return true;
            }
            false
        };
        let lower = |hi: &mut BTreeMap<String, (Option<u64>, BTreeSet<Bound>)>,
                     pool: &str,
                     to: u64,
                     why: BTreeSet<Bound>| {
            if let Some(entry) = hi.get_mut(pool)
                && entry.0.is_none_or(|most| to < most)
            {
                *entry = (Some(to), why);
                return true;
            }
            false
        };
        for (i, r) in ratios.iter().enumerate() {
            let (Some(lo_of), Some(lo_to)) = (lo.get(&r.of).cloned(), lo.get(&r.to).cloned())
            else {
                continue;
            };
            let (hi_of, hi_to) = (hi[&r.of].clone(), hi[&r.to].clone());
            if let Some(least) = r.at_least.map(Proportion::of) {
                // of ≥ least × to
                let want = least.ceil_times(lo_to.0);
                let why: BTreeSet<Bound> = lo_to
                    .1
                    .iter()
                    .cloned()
                    .chain([Bound::RatioAtLeast(i)])
                    .collect();
                changed |= raise(&mut lo, &r.of, want, why);
                if let Some(cap) = hi_of.0.and_then(|most_of| least.floor_over(most_of)) {
                    let why: BTreeSet<Bound> = hi_of
                        .1
                        .iter()
                        .cloned()
                        .chain([Bound::RatioAtLeast(i)])
                        .collect();
                    changed |= lower(&mut hi, &r.to, cap, why);
                }
            }
            if let Some(most) = r.at_most.map(Proportion::of) {
                // of ≤ most × to
                if let Some(most_to) = hi_to.0 {
                    let cap = most.floor_times(most_to);
                    let why: BTreeSet<Bound> = hi_to
                        .1
                        .iter()
                        .cloned()
                        .chain([Bound::RatioAtMost(i)])
                        .collect();
                    changed |= lower(&mut hi, &r.of, cap, why);
                }
                if let Some(want) = most.ceil_over(lo_of.0) {
                    let why: BTreeSet<Bound> = lo_of
                        .1
                        .iter()
                        .cloned()
                        .chain([Bound::RatioAtMost(i)])
                        .collect();
                    changed |= raise(&mut lo, &r.to, want, why);
                } else {
                    changed |= lower(&mut hi, &r.of, 0, BTreeSet::from([Bound::RatioAtMost(i)]));
                }
            }
        }
        if let Some(ceiling) = devices_at_most {
            // Every member's devices, over one denominator, so the sum of
            // members × devices is taken exactly.
            let each: BTreeMap<&String, Proportion> = counts.iter().map(|(p, c)| (p, Proportion::of(c.devices))).collect();
            let places = each.values().map(|d| d.places()).max().unwrap_or(0);
            let scaled: BTreeMap<&String, u128> = each.iter().map(|(p, d)| (*p, d.scaled_to(places))).collect();
            let taken: u128 = counts
                .keys()
                .map(|p| scaled[p].saturating_mul(u128::from(lo[p].0)))
                .fold(0u128, u128::saturating_add);
            let room = u128::from(ceiling).saturating_mul(10u128.pow(places));
            let why_taken: BTreeSet<Bound> = counts
                .keys()
                .filter(|p| scaled[p] > 0 && lo[*p].0 > 0)
                .flat_map(|p| lo[p].1.iter().cloned())
                .chain([Bound::DevicesAtMost])
                .collect();
            if taken > room {
                return Solved::Conflict(why_taken);
            }
            for pool in counts.keys() {
                let own = scaled[pool];
                if own == 0 {
                    continue;
                }
                let rest = taken - own.saturating_mul(u128::from(lo[pool].0));
                let cap = u64::try_from((room - rest) / own).unwrap_or(u64::MAX);
                let why: BTreeSet<Bound> = counts
                    .iter()
                    .filter(|(p, _)| *p != pool && scaled[p] > 0 && lo[*p].0 > 0)
                    .flat_map(|(p, _)| lo[p].1.iter().cloned())
                    .chain([Bound::DevicesAtMost])
                    .collect();
                changed |= lower(&mut hi, pool, cap, why);
            }
        }
        if !changed {
            break;
        }
        if let Some((lo_was, hi_was)) = before {
            if let Some(why) = conflict(&lo, &hi) {
                return Solved::Conflict(why);
            }
            let moving = counts.keys().filter(|p| lo[*p].0 != lo_was[*p].0 || hi[*p].0 != hi_was[*p].0);
            return Solved::Conflict(moving.flat_map(|p| lo[p].1.iter().chain(&hi[p].1)).cloned().collect());
        }
    }
    if let Some(why) = conflict(&lo, &hi) {
        return Solved::Conflict(why);
    }
    Solved::Holds(
        lo.into_iter()
            .map(|(pool, (least, _))| {
                let most = hi[&pool].0;
                (pool, (least, most))
            })
            .collect(),
    )
}

fn replicas(deployment: &Node, diags: &mut Diagnostics) {
    let Some(section) = deployment.get("replicas") else {
        return;
    };
    let pools = pools(deployment);
    let all_pools: Vec<String> = deployment
        .get("pools")
        .and_then(Node::as_map)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let mut named_nothing = false;
    let lines = section.get("pools").and_then(Node::as_map);
    for (key, entry) in lines.into_iter().flatten() {
        if !all_pools.contains(key) {
            named_nothing = true;
            diags.push(Diagnostic::error(
                NAME,
                entry.key_span.clone(),
                format!(
                    "'{key}' under `replicas.pools` is not a pool of this deployment; its pools \
                     are {}.",
                    listed(&all_pools)
                ),
                format!(
                    "Write one of its pools — `{}:`.",
                    all_pools.first().map_or("…", String::as_str)
                ),
            ));
        }
    }
    let mut ratios = Vec::new();
    for line in section
        .get("ratio")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
    {
        let of = line.get("of").and_then(text_of);
        let to = line.get("to").and_then(text_of);
        for (field, name) in [("of", &of), ("to", &to)] {
            if let Some(name) = name
                && !all_pools.contains(name)
            {
                named_nothing = true;
                diags.push(Diagnostic::error(
                    NAME,
                    span_of(line, field).unwrap_or_else(|| line.span.clone()),
                    format!(
                        "The ratio's '{field}: {name}' is not a pool of this deployment; \
                             its pools are {}.",
                        listed(&all_pools)
                    ),
                    format!(
                        "Write one of its pools — `{field}: {}`.",
                        all_pools.first().map_or("…", String::as_str)
                    ),
                ));
            }
        }
        if let (Some(of), Some(to)) = (of, to) {
            ratios.push((
                line,
                Ratio {
                    of,
                    to,
                    at_least: number(line.get("at-least")),
                    at_most: number(line.get("at-most")),
                },
            ));
        }
    }
    if named_nothing {
        return;
    }
    let counts: BTreeMap<String, Count> = pools
        .iter()
        .map(|(name, pool)| {
            let line = lines.and_then(|m| m.get(*name)).map(|e| &e.node);
            let devices = unit_devices(pool);
            let share = pool
                .get("runs-on")
                .and_then(|r| r.get("devices"))
                .and_then(Node::as_list)
                .and_then(|l| l.first())
                .and_then(|d| number(d.get("share")))
                .filter(|s| *s > 0.0 && *s < 1.0)
                .unwrap_or(1.0);
            (
                name.to_string(),
                Count {
                    at_least: whole(line.and_then(|l| l.get("at-least"))).map(|n| n.max(0) as u64),
                    at_most: whole(line.and_then(|l| l.get("at-most"))).map(|n| n.max(0) as u64),
                    listed: line.is_some(),
                    devices: devices as f64 * share,
                },
            )
        })
        .collect();
    let ratio_lines: Vec<&Node> = ratios.iter().map(|(l, _)| *l).collect();
    let ratios: Vec<Ratio> = ratios.into_iter().map(|(_, r)| r).collect();
    let ceiling = whole(section.get("devices-at-most")).map(|n| n.max(0) as u64);
    let Solved::Conflict(why) = solve(&counts, &ratios, ceiling) else {
        return;
    };
    let said: Vec<String> = why
        .iter()
        .map(|b| match b {
            Bound::AtLeast(p) => format!("'{p}' runs at least {}", counts[p].at_least.unwrap_or(1)),
            Bound::AtMost(p) => format!("'{p}' runs at most {}", counts[p].at_most.unwrap_or(0)),
            Bound::One(p) => format!("'{p}' has no line under `replicas.pools`, so it runs one"),
            Bound::RatioAtLeast(i) => format!(
                "'{}' is at least {} × '{}'",
                ratios[*i].of,
                shown(ratios[*i].at_least.unwrap_or(0.0)),
                ratios[*i].to
            ),
            Bound::RatioAtMost(i) => format!(
                "'{}' is at most {} × '{}'",
                ratios[*i].of,
                shown(ratios[*i].at_most.unwrap_or(0.0)),
                ratios[*i].to
            ),
            Bound::DevicesAtMost => {
                let each: Vec<String> = counts
                    .iter()
                    .filter(|(_, c)| c.devices > 0.0)
                    .map(|(p, c)| format!("'{p}' {}", shown(c.devices)))
                    .collect();
                format!(
                    "the deployment uses at most {} devices (each member takes: {})",
                    ceiling.unwrap_or(0),
                    each.join(", ")
                )
            }
        })
        .collect();
    let span = span_of(deployment, "replicas").unwrap_or_else(|| section.span.clone());
    let mut d = Diagnostic::error(
        REPLICAS,
        span,
        format!(
            "No whole numbers of members meet these bounds together: {}.",
            said.join("; ")
        ),
        "Loosen one of the bounds named here — raise an `at-most`, lower an `at-least`, \
         widen the ratio, or raise `devices-at-most` — so that whole numbers of members can \
         meet them all."
            .to_string(),
    );
    for b in &why {
        let at = match b {
            Bound::AtLeast(p) => lines
                .and_then(|m| m.get(p.as_str()))
                .and_then(|e| span_of(&e.node, "at-least")),
            Bound::AtMost(p) => lines
                .and_then(|m| m.get(p.as_str()))
                .and_then(|e| span_of(&e.node, "at-most")),
            Bound::RatioAtLeast(i) => ratio_lines.get(*i).and_then(|l| span_of(l, "at-least")),
            Bound::RatioAtMost(i) => ratio_lines.get(*i).and_then(|l| span_of(l, "at-most")),
            Bound::DevicesAtMost => span_of(section, "devices-at-most"),
            Bound::One(_) => None,
        };
        if let Some(at) = at {
            d = d.with_related(at, "this bound is one of them");
        }
    }
    diags.push(d);
}

// ---------------------------------------------------------------------------
// Mixed hardware (docs/101 §4.11n)
// ---------------------------------------------------------------------------

fn mix_of_pool(
    cat: &Catalogue,
    deployment: &Merged,
    cluster: &Cluster,
    pool_name: &str,
    pool: &Node,
    diags: &mut Diagnostics,
) {
    if !is_mix(pool) {
        return;
    }
    let node = &deployment.node;
    // The route may not send a request to the member that already holds its
    // start: on a mix, that member may be on the slow kind of device.
    for chooser in node
        .get("route")
        .and_then(|r| r.get("chooses-by"))
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
    {
        let Some(kept) = chooser.get("keeps").and_then(text_of) else {
            continue;
        };
        // A scorer with no `at:` chooses among the members that take a
        // request first: those of the pools that run the work it starts at.
        let here = match chooser.get("at").and_then(text_of) {
            Some(at) => at == pool_name,
            None => {
                let route = node.get("route");
                let mut starts = words(route.and_then(|r| r.get("also-starts-at")));
                starts.extend(route.and_then(|r| r.get("starts-at")).and_then(text_of));
                let runs = words(pool.get("runs"));
                starts.iter().any(|w| runs.contains(w))
            }
        };
        if !here {
            continue;
        }
        let scorer = chooser.get("scorer").and_then(text_of).unwrap_or_default();
        diags.push(Diagnostic::error(
            MIX,
            span_of(chooser, "keeps").unwrap_or_else(|| chooser.span.clone()),
            format!(
                "Pool '{pool_name}' runs members on several kinds of device at once, and \
                 scorer '{scorer}' sends each request to the member already holding its start \
                 in '{kept}', whatever kind of device that member is on."
            ),
            format!(
                "Choose the members of '{pool_name}' by load — `chooses-by: [{{scorer: load, \
                 at: {pool_name}}}]` — or run it on one kind of device (`alternatives: \
                 first-that-fits`)."
            ),
        ));
    }
    // A promise of sessions at once is what the slowest class can keep.
    let Some(promised_node) = node
        .get("promises")
        .and_then(|p| p.get("sessions-at-once-at-least"))
    else {
        return;
    };
    let Some(promised) = whole(Some(promised_node)) else {
        return;
    };
    let Some(figures) = cat
        .measurement(&deployment.name)
        .and_then(|m| m.get("per-class"))
        .and_then(Node::as_map)
    else {
        return;
    };
    let mut classes: Vec<&str> = asks(cluster.node, pool)
        .into_iter()
        .flat_map(|a| a.classes.into_iter().map(|(name, _)| name))
        .collect();
    classes.sort_unstable();
    classes.dedup();
    if classes.is_empty() {
        return;
    }
    let mut slowest: Option<(&str, f64)> = None;
    for class in &classes {
        let Some(figure) = figures.get(*class).and_then(|e| number(Some(&e.node))) else {
            return; // a class with no published figure: nothing is decided
        };
        if slowest.is_none_or(|(_, s)| figure < s) {
            slowest = Some((class, figure));
        }
    }
    let Some((class, each)) = slowest else {
        return;
    };
    let members = node
        .get("replicas")
        .and_then(|r| r.get("pools"))
        .and_then(|p| p.get(pool_name))
        .and_then(|l| whole(l.get("at-least")))
        .map_or(1, |n| n.max(0) as u64);
    let held = members as f64 * each;
    if promised as f64 > held + 1e-9 {
        let needed = (promised as f64 / each).ceil() as u64;
        let span = node
            .get("promises")
            .and_then(|p| span_of(p, "sessions-at-once-at-least"))
            .unwrap_or_else(|| promised_node.span.clone());
        diags.push(Diagnostic::error(
            MIX,
            span,
            format!(
                "The deployment promises {promised} sessions at once, and pool '{pool_name}' \
                 mixes kinds of device: at its least it runs {members} member{}, and on its \
                 slowest kind, '{class}', a member keeps {} at once, so it can promise {}.",
                if members == 1 { "" } else { "s" },
                shown(each),
                shown(held.floor())
            ),
            format!(
                "Promise at most {} — `sessions-at-once-at-least: {}` — or raise \
                 `replicas.pools.{pool_name}.at-least` to {needed}.",
                shown(held.floor()),
                shown(held.floor())
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = include_str!("../../../../spec/serving-fit.yaml");

    fn section(name: &str) -> Vec<Node> {
        let table =
            pact_doc::parse_yaml(TABLE, camino::Utf8Path::new("spec/serving-fit.yaml")).unwrap();
        let rows = table
            .get(name)
            .and_then(Node::as_list)
            .unwrap_or_else(|| panic!("serving-fit.yaml has no `{name}:` list"))
            .to_vec();
        assert!(!rows.is_empty(), "serving-fit.yaml `{name}:` has no rows");
        rows
    }

    fn because(row: &Node) -> String {
        row.get("because").and_then(text_of).unwrap_or_default()
    }

    fn yes(node: Option<&Node>) -> bool {
        node.and_then(text_of).as_deref() == Some("yes")
    }

    #[test]
    fn every_layout_in_the_shared_table_fills_as_it_says() {
        for row in section("layouts") {
            let why = because(&row);
            let parallel = layout_of(row.get("parallel").and_then(Node::as_map).unwrap());
            let relations: BTreeMap<String, Occupies> = row
                .get("relations")
                .and_then(Node::as_map)
                .map(|m| {
                    m.iter()
                        .map(|(k, e)| (k.clone(), Occupies::of_token(&e.node)))
                        .collect()
                })
                .unwrap_or_default();
            let relation = |a: &str| relations.get(a).cloned().unwrap_or(Occupies::Multiplies);
            let nesting = words(row.get("nesting"));
            let filled = fill(&parallel, &relation, &nesting);
            let pods = whole(row.get("pods")).unwrap_or(1) as u64;
            let per_pod = whole(row.get("devices-per-pod")).unwrap() as u64;
            assert_eq!(
                filled.devices,
                whole(row.get("fills")).unwrap() as u64,
                "{why}"
            );
            let faults: Vec<&str> = filled.faults.iter().map(LayoutFault::word).collect();
            assert_eq!(faults, words(row.get("faults")), "{why}");
            let fits = filled.devices == pods * per_pod && filled.faults.is_empty();
            assert_eq!(fits, yes(row.get("fits")), "{why}");
            if let Some(says) = row.get("says").and_then(text_of) {
                assert_eq!(
                    layout_message("parallel", &filled, pods, per_pod),
                    says,
                    "{why}"
                );
            }
            if let Some(fix) = row.get("fix").and_then(text_of) {
                assert_eq!(layout_fix(&parallel, &filled, pods, per_pod), fix, "{why}");
            }
        }
    }

    #[test]
    fn every_sharing_in_the_shared_table_decides_as_it_says() {
        for row in section("shares") {
            let why = because(&row);
            let pools: Vec<Sharer> = row
                .get("pools")
                .and_then(Node::as_map)
                .unwrap()
                .iter()
                .map(|(name, e)| Sharer {
                    name: name.clone(),
                    sharing: e.node.get("sharing").and_then(text_of),
                    share: number(e.node.get("share")).unwrap_or(1.0),
                    with: words(e.node.get("with")),
                })
                .collect();
            let faults = share_faults(&pools, &words(row.get("cluster")));
            let got: Vec<&str> = faults.iter().map(ShareFault::word).collect();
            assert_eq!(got, words(row.get("faults")), "{why}");
            assert_eq!(faults.is_empty(), yes(row.get("fits")), "{why}");
            if let Some(says) = row.get("says").and_then(text_of) {
                let allows = words(row.get("cluster"));
                assert_eq!(faults[0].message("site-a", &allows), says, "{why}");
            }
        }
    }

    #[test]
    fn every_replica_system_in_the_shared_table_solves_as_it_says() {
        for row in section("replicas") {
            let why = because(&row);
            let counts: BTreeMap<String, Count> = row
                .get("pools")
                .and_then(Node::as_map)
                .unwrap()
                .iter()
                .map(|(name, e)| {
                    let n = &e.node;
                    (
                        name.clone(),
                        Count {
                            at_least: whole(n.get("at-least")).map(|v| v as u64),
                            at_most: whole(n.get("at-most")).map(|v| v as u64),
                            listed: !yes(n.get("unlisted")),
                            devices: number(n.get("devices")).unwrap_or(1.0),
                        },
                    )
                })
                .collect();
            let ratios: Vec<Ratio> = row
                .get("ratio")
                .and_then(Node::as_list)
                .unwrap_or(&[])
                .iter()
                .map(|r| Ratio {
                    of: r.get("of").and_then(text_of).unwrap(),
                    to: r.get("to").and_then(text_of).unwrap(),
                    at_least: number(r.get("at-least")),
                    at_most: number(r.get("at-most")),
                })
                .collect();
            let ceiling = whole(row.get("devices-at-most")).map(|v| v as u64);
            let solved = solve(&counts, &ratios, ceiling);
            match (&solved, yes(row.get("holds"))) {
                (Solved::Holds(bounds), true) => {
                    if let Some(want) = row.get("narrows-to").and_then(Node::as_map) {
                        for (pool, e) in want {
                            let pair = e.node.as_list().unwrap();
                            let least = whole(pair.first()).unwrap() as u64;
                            let most = whole(pair.get(1)).map(|v| v as u64);
                            assert_eq!(bounds[pool], (least, most), "{why}: {pool}");
                        }
                    }
                }
                (Solved::Conflict(bounds), false) => {
                    let mut got: Vec<String> = bounds.iter().map(Bound::key).collect();
                    got.sort();
                    let mut want = words(row.get("conflict"));
                    want.sort();
                    assert_eq!(got, want, "{why}");
                }
                (other, holds) => panic!("{why}: expected holds = {holds}, got {other:?}"),
            }
        }
    }

    #[test]
    fn every_device_asked_for_in_the_shared_table_finds_the_classes_it_says() {
        for row in section("devices") {
            let why = because(&row);
            let classes = row.get("classes").and_then(Node::as_map).unwrap();
            let needs = row.get("needs").and_then(Node::as_map).unwrap();
            let mut found = Vec::new();
            let mut unreadable = false;
            for (name, class) in classes {
                let verdicts: Vec<Holds> = needs
                    .iter()
                    .map(|(k, e)| holds(&class.node, k, &text_of(&e.node).unwrap()))
                    .collect();
                unreadable |= verdicts.contains(&Holds::Unreadable);
                if verdicts.iter().all(|h| *h == Holds::Yes) {
                    found.push(name.clone());
                }
            }
            if yes(row.get("unreadable")) {
                assert!(unreadable, "{why}");
            } else {
                assert!(!unreadable, "{why}");
                assert_eq!(found, words(row.get("matches")), "{why}");
            }
        }
    }

    #[test]
    fn a_level_holds_machines_when_it_contains_the_machine() {
        let levels: BTreeMap<String, Vec<String>> = [
            ("node", vec![]),
            ("rack", vec!["node"]),
            ("row", vec!["rack"]),
            ("socket", vec![]),
            ("loop-a", vec!["loop-b"]),
            ("loop-b", vec!["loop-a"]),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.into_iter().map(String::from).collect()))
        .collect();
        assert!(holds_machines(&levels, "rack"));
        assert!(holds_machines(&levels, "row"), "through `contains:`");
        assert!(!holds_machines(&levels, "node"), "one machine");
        assert!(!holds_machines(&levels, "socket"));
        assert!(!holds_machines(&levels, "loop-a"), "a loop of levels ends");
        assert!(!holds_machines(&levels, "nowhere"));
    }

    #[test]
    fn an_axis_on_its_own_ranks_in_a_loop_still_takes_devices() {
        let relation = |a: &str| match a {
            "x" => Occupies::Within("y".into()),
            "y" => Occupies::Within("x".into()),
            _ => Occupies::Multiplies,
        };
        let filled = fill(&[("x".into(), 2), ("y".into(), 2)], &relation, &[]);
        assert_eq!(filled.devices, 4);
    }
}
