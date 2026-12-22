//! **The diff over observed state** (docs/102 §8.1, §8.6, §8.7; §15 test 14).
//!
//! The target revision's resolved deployment is compared with what is
//! OBSERVED running — never with the previous revision's spec. For every
//! field path of the target's fields table and of each revision a unit runs
//! (less `not-diffed:`), the running value is:
//!
//! 1. the value the target reported (`fields[]` of the observed state),
//!    when it reported one;
//! 2. else the stored value of the revision the pool's units actually run
//!    (the revision most of the pool's replicas run, ties by label), for a
//!    path of one pool (`pools.<p>.…`, `replicas.pools.<p>.…`);
//! 3. else, for a path of the deployment, the stored value of the revision
//!    most replicas of the whole deployment run.
//!
//! A path whose running and target values differ is one [`FieldChange`],
//! classed by `spec/serving-change.yaml` ([`ChangeTable::class_of`]): a
//! topology path is T whatever it is bound at, and the derived edges of the
//! target and of what runs are compared — an edge is added when it is new
//! or now carries what runs (`does`), removed when it is gone or no longer
//! does.
//!
//! **What the revision was locked to.** An input of the target's lock that
//! moved under a running revision is a change too, when the observed state
//! carries that revision's lock inputs: `spec/serving-change.yaml` says the
//! class and the pools of each (`platform-inputs:`, `lock-inputs:`) — an
//! engine record is P on the pools that run it, a model's row U on those that
//! load it — or that nothing running reads it.
//!
//! **Units** (each at the revision it runs now; a `build` at the target's).
//! Each observed unit at a revision other than the target's is
//! `replace`d when its own stored revision differs from the target at a
//! start-bound (U), topology (T) or platform (P) change of its pool — a change
//! of one of these classes that names no pool is every pool's, unless
//! `starts-nothing:` lists it; `retire`d
//! when its pool is gone; else kept (it is relabelled, not restarted). A
//! target pool whose kept and replaced units fall short of its `at-least` is
//! `build`. A replacement adds U to the classes: a role change is T and U,
//! never R (a role is `runs`).
//!
//! **Migrations** (`revision.migrate`). A kept store moves (`kv.export` →
//! `kv.import`) only when the running end's engine lists `kv.export`, the
//! target end's lists `kv.import`, and the state fingerprints of the two ends
//! are known and equal; otherwise it is replayed (recomputed by the target:
//! exact). A move through a codec its engine marks lossy (`packed-as:`
//! naming a lossy precision) is lossy, and owes the gate. What the engines
//! list is the catalogue's ([`EngineFacts`]); without it nothing is moved.
//!
//! **Refused**: a control plane older than the target lock `needs:`
//! ([`SKEW`]); an observation too old or partial to plan from
//! ([`crate::observed::STALE`]) — then nothing else is said, so nothing is
//! planned from it.
//!
//! Owner: slice S6.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::Catalogue;
use pact_loader::serving::lock::{self, Lock};
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Value, json};

use super::classes::ChangeTable;
use super::{Class, Diff, FieldChange, Migration, MoveHow, OnDrift, RevisionRef, UnitAction, UnitChange};
use crate::Refusal;
use crate::observed::{self, Observed};

/// A control plane older than what the target revision needs.
pub const SKEW: &str = "serving/a-control-plane-older-than-the-revision-needs";

/// The verb a kept state is sent with, and the one it is taken in with.
pub const EXPORT: &str = "kv.export";
pub const IMPORT: &str = "kv.import";

/// What the catalogue says of engines and plugins that a resolved deployment
/// does not carry: the verbs each lists, and the precisions each marks lossy.
/// Keyed by the engine's or plugin's name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineFacts {
    pub verbs: BTreeMap<String, BTreeSet<String>>,
    pub lossy: BTreeMap<String, BTreeSet<String>>,
}

impl EngineFacts {
    /// Every engine record's and engine-plugin record's `verbs:` keys and
    /// `precisions:` marked `lossy: yes`.
    pub fn from_catalogue(cat: &Catalogue) -> EngineFacts {
        let mut f = EngineFacts::default();
        let mut read = |name: &str, node: &pact_doc::Node| {
            let keys = |section: &str| -> Vec<String> {
                node.get(section)
                    .and_then(pact_doc::Node::as_map)
                    .map(|m| m.iter().map(|(k, _)| k.clone()).collect())
                    .unwrap_or_default()
            };
            f.verbs.insert(name.to_string(), keys("verbs").into_iter().collect());
            let lossy: BTreeSet<String> = node
                .get("precisions")
                .and_then(pact_doc::Node::as_map)
                .map(|m| {
                    m.iter()
                        .filter(|(_, e)| e.node.get("lossy").and_then(pact_loader::serving::text_of).is_some_and(|v| v == "yes" || v == "true"))
                        .map(|(k, _)| k.clone())
                        .collect()
                })
                .unwrap_or_default();
            f.lossy.insert(name.to_string(), lossy);
        };
        for map in [cat.engines(), cat.subject("engine-plugins")].into_iter().flatten() {
            for (name, e) in map.iter() {
                read(name, &e.node);
            }
        }
        f
    }

    fn lists(&self, names: &[String], verb: &str) -> bool {
        names.iter().any(|n| self.verbs.get(n).is_some_and(|v| v.contains(verb)))
    }

    fn is_lossy(&self, names: &[String], codec: &str) -> bool {
        names.iter().any(|n| self.lossy.get(n).is_some_and(|v| v.contains(codec)))
    }
}

// ---------------------------------------------------------------------------
// A compiled revision, read as JSON (the target's own `to_json`, or a stored
// one): the same reader for both, so nothing is compared across two shapes.

/// One revision's compiled form, read.
pub(crate) struct View {
    /// path → (value, bound-at).
    pub fields: BTreeMap<String, (Value, String)>,
    /// pool name → its printed node.
    pub pools: BTreeMap<String, Value>,
    pub works: Vec<Value>,
    pub keeps: BTreeMap<String, Value>,
    /// edge id → its strength (`does`, `may`).
    pub edges: BTreeMap<String, String>,
    /// The cluster slice, `Null` when the revision has none.
    pub cluster: Value,
}

impl View {
    pub(crate) fn of(v: &Value) -> View {
        let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let named = |k: &str| -> BTreeMap<String, Value> {
            list(k)
                .into_iter()
                .filter_map(|x| Some((x.get("name")?.as_str()?.to_string(), x)))
                .collect()
        };
        View {
            fields: list("fields")
                .into_iter()
                .filter_map(|f| {
                    let path = f.get("path")?.as_str()?.to_string();
                    let bound = f.get("bound-at").and_then(Value::as_str).unwrap_or("start").to_string();
                    // One spelling for one meaning: a revision stored before
                    // that rule is read through it.
                    let value = pact_loader::serving::resolved::fields::normal(&path, f.get("value").cloned().unwrap_or(Value::Null));
                    Some((path, (value, bound)))
                })
                .collect(),
            pools: named("pools"),
            works: list("works"),
            keeps: named("keeps"),
            edges: list("edges")
                .into_iter()
                .filter_map(|e| Some((e.get("id")?.as_str()?.to_string(), e.get("strength").and_then(Value::as_str).unwrap_or("may").to_string())))
                .collect(),
            cluster: v.get("cluster").cloned().unwrap_or(Value::Null),
        }
    }

    /// The pools a kept store is in: its home, else every pool.
    fn homes(&self, keep: &str) -> Vec<String> {
        match self.keeps.get(keep).map(|k| k.get("home").and_then(Value::as_str)) {
            Some(Some(home)) => vec![home.to_string()],
            Some(None) => self.pools.keys().cloned().collect(),
            None => Vec::new(),
        }
    }

    /// The device classes `pool` is placed on.
    fn classes_of(&self, pool: &str) -> BTreeSet<String> {
        self.pools
            .get(pool)
            .and_then(|p| p.get("assignment"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|g| g.get("class")?.as_str().map(str::to_string))
            .collect()
    }

    fn value(&self, path: &str) -> Option<&Value> {
        self.fields.get(path).map(|(v, _)| v)
    }

    fn strings(v: Option<&Value>) -> Vec<String> {
        v.and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
    }

    /// The pools that run `work`.
    fn pools_running(&self, work: &str) -> Vec<String> {
        self.pools
            .iter()
            .filter(|(_, p)| View::strings(p.get("runs")).iter().any(|w| w == work))
            .map(|(n, _)| n.clone())
            .collect()
    }

    /// The pool's unit id.
    pub(crate) fn unit_of(&self, pool: &str) -> Option<String> {
        self.pools.get(pool)?.get("unit")?.get("id")?.as_str().map(str::to_string)
    }

    /// The engine and the plugins a pool runs, by name.
    pub(crate) fn engine_names(&self, pool: &str) -> Vec<String> {
        let Some(e) = self.pools.get(pool).and_then(|p| p.get("engine")) else {
            return Vec::new();
        };
        let mut out: Vec<String> = e.get("name").and_then(Value::as_str).map(str::to_string).into_iter().collect();
        out.extend(View::strings(e.get("plugins")));
        out
    }

    /// The fingerprints of the engine-state ports carrying `payload` on the
    /// works `pools` run; `None` when one is unknown or has an unknown part
    /// (a fingerprint with an unknown part decides nothing).
    pub(crate) fn fingerprints(&self, payload: &str, pools: &[String]) -> Option<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        for w in &self.works {
            let on: Vec<String> = View::strings(w.get("pools"));
            if !pools.is_empty() && !on.iter().any(|p| pools.contains(p)) {
                continue;
            }
            for port in w.get("ports").and_then(Value::as_array).into_iter().flatten() {
                if port.get("payload").and_then(Value::as_str) != Some(payload) {
                    continue;
                }
                let unknown = port.get("unknown").and_then(Value::as_array).is_some_and(|u| !u.is_empty());
                match port.get("fingerprint").and_then(Value::as_str) {
                    Some(fp) if !unknown => {
                        out.insert(fp.to_string());
                    }
                    _ => return None,
                }
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

/// The pool a field path belongs to, when it is one pool's.
pub(crate) fn pool_of_path(path: &str) -> Option<String> {
    let s: Vec<&str> = path.split('.').collect();
    match s.as_slice() {
        ["pools", p, ..] | ["replicas", "pools", p, ..] => Some((*p).to_string()),
        _ => None,
    }
}

/// The pools a change to `path` touches in `views`: the path's own pool; the
/// pools running a work; a hand-off's two ends; a kept store's home, every
/// pool where it names none; every pool, for the cluster.
fn pools_named(path: &str, views: &[&View]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(p) = pool_of_path(path) {
        out.insert(p);
    }
    let s: Vec<&str> = path.split('.').collect();
    for v in views {
        match s.as_slice() {
            ["cluster", ..] => out.extend(v.pools.keys().cloned()),
            ["work", w, ..] => out.extend(v.pools_running(w)),
            ["hand-offs", h, ..] => {
                for end in ["from", "to"] {
                    if let Some(Value::String(p)) = v.value(&format!("hand-offs.{h}.{end}"))
                        && v.pools.contains_key(p)
                    {
                        out.insert(p.clone());
                    }
                }
            }
            ["keeps", k, ..] => out.extend(v.homes(k)),
            _ => {}
        }
    }
    out
}

/// [`pools_named`]; and a change of class U, T or P that names no pool
/// touches every pool, unless `spec/serving-change.yaml` says its path
/// starts nothing (`starts-nothing:`): no change that replaces units ends as
/// a shift between units that are the same.
fn pools_touched(table: &ChangeTable, class: Class, path: &str, views: &[&View]) -> Vec<String> {
    let named = pools_named(path, views);
    if named.is_empty() && matches!(class, Class::U | Class::T | Class::P) && !table.starts_nothing(path) {
        return every_pool(views);
    }
    named.into_iter().collect()
}

fn every_pool(views: &[&View]) -> Vec<String> {
    views.iter().flat_map(|v| v.pools.keys().cloned()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// The pools the moved lock input `key` touches, by its row's `pools:`
/// ([`super::classes::InputRow`]); `None` when what moved in it is nothing a
/// revision was compiled from (a cluster's description). `was` is the
/// running revision, `tv` the target.
fn pools_of_input(key: &str, row: &super::classes::InputRow, was: &View, tv: &View) -> Option<Vec<String>> {
    let views = [was, tv];
    let fixed = row.key.split('/').take_while(|s| !s.contains('*')).count();
    let name = key.splitn(fixed + 1, '/').last().unwrap_or(key);
    let mut out: BTreeSet<String> = BTreeSet::new();
    for v in views {
        match row.pools.as_str() {
            "engine" => {
                let last = key.rsplit('/').next().unwrap_or(key);
                out.extend(v.pools.keys().filter(|p| v.engine_names(p).iter().any(|n| n == last)).cloned());
            }
            "model" => {
                out.extend(v.pools.iter().filter(|(_, p)| View::strings(p.get("models")).iter().any(|m| m == name)).map(|(p, _)| p.clone()));
                for w in v.works.iter().filter(|w| w.get("model").and_then(Value::as_str) == Some(name)) {
                    out.extend(View::strings(w.get("pools")));
                }
            }
            "settings" => {
                let says = |x: &Value| x.as_str() == Some(name) || x.as_array().is_some_and(|a| a.iter().any(|y| y.as_str() == Some(name)));
                out.extend(v.fields.iter().filter(|(path, (x, _))| path.split('.').nth(2) == Some("settings") && says(x)).filter_map(|(path, _)| pool_of_path(path)));
                // An artefact no setting names is one the gate or the bundle reads.
            }
            "stores" | "hand-offs" => {
                let says = |x: &Value| x.as_str() == Some(name) || x.as_array().is_some_and(|a| a.iter().any(|y| y.as_str() == Some(name)));
                let head = if row.pools == "stores" { "keeps." } else { "hand-offs." };
                for (path, _) in v.fields.iter().filter(|(path, (x, _))| path.starts_with(head) && says(x)) {
                    out.extend(pools_named(path, &[v]));
                }
            }
            "none" => return Some(Vec::new()),
            _ => {}
        }
    }
    if row.pools == "assigned" {
        // What a unit is placed by: the slice without the site's machines,
        // its classes compared one by one.
        let without = |v: &View| -> Value {
            let mut c = v.cluster.clone();
            if let Some(m) = c.as_object_mut() {
                m.shift_remove("machines");
                m.shift_remove("classes");
            }
            c
        };
        if was.cluster.is_null() || tv.cluster.is_null() || without(was) != without(tv) {
            return Some(every_pool(&views));
        }
        let classes = |v: &View| -> BTreeMap<String, Value> {
            let all = v.cluster.get("classes").and_then(Value::as_array).cloned().unwrap_or_default();
            all.into_iter().filter_map(|c| Some((c.get("name")?.as_str()?.to_string(), c))).collect()
        };
        let (a, b) = (classes(was), classes(tv));
        let moved: BTreeSet<&String> = a.keys().chain(b.keys()).filter(|c| a.get(*c) != b.get(*c)).collect();
        for v in views {
            out.extend(v.pools.keys().filter(|p| v.classes_of(p).iter().any(|c| moved.contains(c))).cloned());
        }
        return (!out.is_empty()).then(|| out.into_iter().collect());
    }
    // A row said to touch pools that names none it can find (a model written
    // by another of its names) touches every pool.
    if out.is_empty() && !matches!(row.pools.as_str(), "engine" | "settings") {
        return Some(every_pool(&views));
    }
    Some(out.into_iter().collect())
}

/// The pool an observed unit belongs to.
fn pool_of_unit(u: &pact_loader::serving::resolved::ObservedUnit, views: &[&View]) -> Option<String> {
    // The pool label as a target spells it is the pool's name unless the
    // name is no DNS label; then the unit id says which pool it is.
    if let Some(p) = &u.pool
        && views.iter().any(|v| v.pools.contains_key(p))
    {
        return Some(p.clone());
    }
    views
        .iter()
        .find_map(|v| v.pools.keys().find(|p| v.unit_of(p).as_deref() == Some(u.unit.as_str())).cloned())
        .or_else(|| u.pool.clone())
}

fn weight(u: &pact_loader::serving::resolved::ObservedUnit) -> i64 {
    super::members::replicas(u)
}

/// The revision most of `units`' replicas run; ties to the lower label.
fn most_run<'a>(units: impl Iterator<Item = &'a pact_loader::serving::resolved::ObservedUnit>) -> Option<String> {
    let mut by: BTreeMap<String, i64> = BTreeMap::new();
    for u in units {
        if let Some(r) = &u.revision {
            *by.entry(r.clone()).or_default() += weight(u);
        }
    }
    by.into_iter().fold(None::<(String, i64)>, |best, (r, n)| match best {
        Some((b, m)) if m >= n => Some((b, m)),
        _ => Some((r, n)),
    })
    .map(|(r, _)| r)
}

/// The diff of `target` (locked by `target_lock`) against `observed`, with no
/// catalogue: a kept store is never moved, only replayed.
pub fn diff(target: &ResolvedDeployment, target_lock: &Lock, observed: &Observed) -> Diff {
    diff_with(target, target_lock, observed, &EngineFacts::default())
}

/// [`diff`], with what the catalogue says of the engines (`facts`), so a kept
/// store may be moved where both ends list the verbs.
pub fn diff_with(target: &ResolvedDeployment, target_lock: &Lock, observed: &Observed, facts: &EngineFacts) -> Diff {
    let table = ChangeTable::compiled();
    let mut running: Vec<RevisionRef> = observed
        .running
        .iter()
        .map(|r| RevisionRef {
            spec: r.spec.clone(),
            lock: r.lock.clone(),
            short: r.short.clone(),
        })
        .collect();
    running.sort();
    let mut d = Diff {
        deployment: target.deployment.clone(),
        target: RevisionRef::of(target, target_lock),
        running,
        changes: Vec::new(),
        classes: BTreeSet::new(),
        topology: false,
        edges_added: Vec::new(),
        edges_removed: Vec::new(),
        units: Vec::new(),
        migrations: Vec::new(),
        drift: Vec::new(),
        refusals: Vec::new(),
    };

    // A control plane that cannot carry the revision refuses it.
    for u in lock::unmet(&target_lock.needs, &observed.control_plane) {
        d.refusals.push(
            Refusal::new(
                SKEW,
                format!(
                    "revision {} needs {} {}, and the running control plane {}",
                    target_lock.short(),
                    u.piece,
                    u.needs,
                    u.has.as_ref().map_or_else(|| "does not say it has one".to_string(), |h| format!("has {h}"))
                ),
                format!("{} at least {}", u.piece, u.needs),
                u.has.clone().unwrap_or_else(|| "none".to_string()),
                "Upgrade the control plane to a `pact` that reads this revision before applying it.",
            )
            .on(format!("needs.{}", u.piece)),
        );
    }
    // Nothing is planned from an observation too old or partial to trust.
    let stale = observed::stale(observed, &[]);
    if !stale.is_empty() {
        d.refusals.extend(stale);
        return d;
    }

    let target_short = target_lock.short();
    let tv = View::of(&target.to_json());
    let stored: BTreeMap<String, View> = observed
        .running
        .iter()
        .map(|s| (s.short.clone(), View::of(&s.compiled)))
        .collect();
    let all: Vec<&View> = std::iter::once(&tv).chain(stored.values()).collect();

    // Which revision each pool's units run, and the deployment's; a unit's
    // leader and worker rows are one unit.
    let seen_units = super::members::folded(&observed.slice.units);
    let unit_pools: Vec<Option<String>> = seen_units.iter().map(|u| pool_of_unit(u, &all)).collect();
    let mut pool_rev: BTreeMap<String, String> = BTreeMap::new();
    let pools_seen: BTreeSet<String> = unit_pools.iter().flatten().cloned().collect();
    for p in &pools_seen {
        let units = seen_units.iter().zip(&unit_pools).filter(|(_, q)| q.as_deref() == Some(p.as_str())).map(|(u, _)| u);
        if let Some(r) = most_run(units) {
            pool_rev.insert(p.clone(), r);
        }
    }
    let main_rev = most_run(seen_units.iter());
    let view_of = |path: &str| -> Option<&View> {
        let rev = match pool_of_path(path) {
            Some(p) => pool_rev.get(&p)?,
            None => main_rev.as_ref()?,
        };
        stored.get(rev)
    };

    // Drift: a value the target reports that PACT did not write.
    let stored_value = |path: &str| view_of(path).and_then(|v| v.value(path)).cloned();
    d.drift = super::drift::events(target, &observed.slice.fields, &stored_value, &table);

    // Field changes.
    let used: BTreeSet<&String> = pool_rev.values().chain(main_rev.iter()).collect();
    let mut paths: BTreeSet<String> = tv.fields.keys().cloned().collect();
    for r in &used {
        if let Some(v) = stored.get(*r) {
            paths.extend(v.fields.keys().cloned());
        }
    }
    for path in paths.into_iter().filter(|p| table.diffed(p)) {
        let target_value = tv.value(&path).cloned();
        let observed_value = observed.slice.fields.iter().find(|f| f.path == path).map(|f| f.value.clone());
        let stored_here = view_of(&path).and_then(|v| v.value(&path)).cloned();
        let running_value = observed_value.or_else(|| stored_here.clone());
        if running_value == target_value {
            continue;
        }
        // Drift the deployment does not revert is reported, never undone by
        // a change the revision did not ask for.
        let kept_drift = d.drift.iter().any(|e| e.path == path && e.on_drift != OnDrift::Revert);
        if kept_drift && stored_here == target_value {
            continue;
        }
        let bound_at = tv
            .fields
            .get(&path)
            .or_else(|| view_of(&path).and_then(|v| v.fields.get(&path)))
            .map_or_else(|| "start".to_string(), |(_, b)| b.clone());
        let class = table.class_of(&path, &bound_at);
        let views: Vec<&View> = std::iter::once(&tv).chain(view_of(&path)).collect();
        d.changes.push(FieldChange {
            pools: pools_touched(&table, class, &path, &views),
            path,
            running: running_value,
            target: target_value,
            bound_at,
            class,
        });
    }
    for c in &d.changes {
        d.classes.insert(c.class);
        if c.class == Class::T {
            d.topology = true;
        }
    }

    // What the lock of each running revision names that has moved under it:
    // the platform, a model's row, the site. Pool → what moved, by revision.
    let mut under: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    let at_all: BTreeSet<&String> = seen_units.iter().filter_map(|u| u.revision.as_ref()).chain(used.iter().copied()).collect();
    for r in at_all.into_iter().filter(|r| **r != target_short) {
        let (Some(inputs), Some(view)) = (observed.lock_inputs(r), stored.get(r)) else {
            continue;
        };
        for key in lock::inputs_moved(&inputs, &target_lock.inputs, |_| true) {
            let row = table.input_row(&key);
            let Some(class) = row.class else { continue };
            // An input one side alone has came or went with a field that
            // names it, which is compared.
            if !table.is_platform_input(&key) && !(inputs.contains_key(&key) && target_lock.inputs.contains_key(&key)) {
                continue;
            }
            let Some(pools) = pools_of_input(&key, &row, view, &tv) else {
                continue;
            };
            if matches!(class, Class::U | Class::T | Class::P) {
                let what = if row.pools == "engine" { "its platform".to_string() } else { key.clone() };
                for p in &pools {
                    under.entry(r.clone()).or_default().entry(p.clone()).or_default().insert(what.clone());
                }
            }
            if !d.changes.iter().any(|c| c.path == key) {
                d.changes.push(FieldChange {
                    path: key.clone(),
                    running: inputs.get(&key).map(|v| json!(v)),
                    target: target_lock.inputs.get(&key).map(|v| json!(v)),
                    bound_at: "start".to_string(),
                    class,
                    pools,
                });
            }
            d.classes.insert(class);
        }
    }

    // Derived edges, when the topology moved.
    if d.topology
        && let Some(v) = main_rev.as_ref().and_then(|r| stored.get(r))
    {
        // An edge is added when it is new or now carries what runs (`does`),
        // removed when it is gone or no longer does.
        let gained = |a: &BTreeMap<String, String>, b: &BTreeMap<String, String>| -> Vec<String> {
            a.iter()
                .filter(|(id, s)| b.get(*id).is_none_or(|t| s.as_str() == "does" && t != "does"))
                .map(|(id, _)| id.clone())
                .collect()
        };
        d.edges_added = gained(&tv.edges, &v.edges);
        d.edges_removed = gained(&v.edges, &tv.edges);
    }

    // Units.
    let mut ready_after: BTreeMap<String, i64> = BTreeMap::new();
    for (u, pool) in seen_units.iter().zip(&unit_pools) {
        let Some(pool) = pool.clone() else { continue };
        let at = u.revision.clone().unwrap_or_default();
        let ready = u.ready.unwrap_or_else(|| weight(u));
        let (action, why) = if !tv.pools.contains_key(&pool) {
            (UnitAction::Retire, format!("pool '{pool}' is not in revision {target_short}"))
        } else if at == target_short {
            *ready_after.entry(pool.clone()).or_default() += ready;
            (UnitAction::Keep, format!("it runs revision {target_short}"))
        } else {
            let Some(was) = stored.get(&at) else { continue };
            let moved: Vec<String> = was
                .fields
                .keys()
                .chain(tv.fields.keys())
                .filter(|p| table.diffed(p))
                .filter(|p| was.value(p) != tv.value(p))
                .filter(|p| {
                    let bound = tv.fields.get(*p).or_else(|| was.fields.get(*p)).map_or("start", |(_, b)| b.as_str());
                    let class = table.class_of(p, bound);
                    matches!(class, Class::U | Class::T) && pools_touched(&table, class, p, &[&tv, was]).contains(&pool)
                })
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let beneath: Vec<String> = under.get(&at).and_then(|ps| ps.get(&pool)).into_iter().flatten().cloned().collect();
            if moved.is_empty() && beneath.is_empty() {
                *ready_after.entry(pool.clone()).or_default() += ready;
                (UnitAction::Keep, format!("nothing it was started with differs from revision {target_short}"))
            } else {
                *ready_after.entry(pool.clone()).or_default() += weight(u);
                let mut what: Vec<String> = moved.iter().take(3).cloned().collect();
                if moved.len() > 3 {
                    what.push(format!("{} more", moved.len() - 3));
                }
                what.extend(beneath);
                (UnitAction::Replace, format!("it runs revision {at}, which differs from {target_short} in {}", what.join(", ")))
            }
        };
        d.units.push(UnitChange {
            unit: u.unit.clone(),
            pool,
            at,
            action,
            why,
        });
    }
    for (pool, node) in &tv.pools {
        let at_least = node.get("replicas").and_then(|r| r.get("at-least")).and_then(Value::as_i64).unwrap_or(1);
        let have = ready_after.get(pool).copied().unwrap_or(0);
        if have < at_least {
            let new = !pools_seen.contains(pool);
            d.units.push(UnitChange {
                unit: tv.unit_of(pool).unwrap_or_else(|| pool.clone()),
                pool: pool.clone(),
                at: target_short.clone(),
                action: UnitAction::Build,
                why: if new {
                    format!("pool '{pool}' runs no unit, and revision {target_short} wants at least {at_least}")
                } else {
                    format!("{have} of the {at_least} unit(s) pool '{pool}' wants at least are ready")
                },
            });
            d.classes.insert(if new { Class::T } else { Class::C });
        }
    }
    if d.units.iter().any(|u| matches!(u.action, UnitAction::Replace)) {
        d.classes.insert(Class::U);
    }
    if d.units.iter().any(|u| matches!(u.action, UnitAction::Retire)) {
        d.classes.insert(Class::T);
        d.topology = true;
    }

    // Kept state carried across.
    d.migrations = migrations(&tv, main_rev.as_ref().and_then(|r| stored.get(r)), facts);
    if !d.migrations.is_empty() {
        d.classes.insert(Class::S);
    }

    d.changes.sort_by(|a, b| a.path.cmp(&b.path));
    d.units.sort_by(|a, b| (&a.unit, &a.at, a.action).cmp(&(&b.unit, &b.at, b.action)));
    d.units.dedup();
    d.migrations.sort_by(|a, b| a.keep.cmp(&b.keep));
    d
}

/// How each kept store `revision.migrate` names crosses from `was` to the
/// target `tv`.
fn migrations(tv: &View, was: Option<&View>, facts: &EngineFacts) -> Vec<Migration> {
    let Some(was) = was else { return Vec::new() };
    let names = View::strings(tv.value("revision.migrate"));
    let mut out = Vec::new();
    for keep in names {
        let (Some(to_keep), Some(_)) = (tv.keeps.get(&keep), was.keeps.get(&keep)) else {
            continue;
        };
        let kind = to_keep.get("kind").and_then(Value::as_str).unwrap_or("kv").to_string();
        let (from_pools, to_pools) = (was.homes(&keep), tv.homes(&keep));
        let from_engines: Vec<String> = from_pools.iter().flat_map(|p| was.engine_names(p)).collect();
        let to_engines: Vec<String> = to_pools.iter().flat_map(|p| tv.engine_names(p)).collect();
        let listed = facts.lists(&from_engines, EXPORT) && facts.lists(&to_engines, IMPORT);
        let (from_fp, to_fp) = (was.fingerprints(&kind, &from_pools), tv.fingerprints(&kind, &to_pools));
        let same = matches!((&from_fp, &to_fp), (Some(a), Some(b)) if a == b);
        let codec = to_keep.get("packed-as").and_then(Value::as_str).map(str::to_string);
        let m = if listed && same {
            let lossy = codec.as_deref().is_some_and(|c| facts.is_lossy(&from_engines, c) || facts.is_lossy(&to_engines, c));
            Migration {
                keep: keep.clone(),
                how: MoveHow::Move,
                lossy,
                why: match (&codec, lossy) {
                    (Some(c), true) => format!("both ends list `{EXPORT}`/`{IMPORT}` and the state is the same; it moves packed as '{c}', which is lossy"),
                    (Some(c), false) => format!("both ends list `{EXPORT}`/`{IMPORT}` and the state is the same; it moves packed as '{c}', which is exact"),
                    (None, _) => format!("both ends list `{EXPORT}`/`{IMPORT}` and the state is the same"),
                },
            }
        } else {
            Migration {
                keep: keep.clone(),
                how: MoveHow::Replay,
                lossy: false,
                why: if !listed {
                    format!("the engines do not list `{EXPORT}` and `{IMPORT}`; the target recomputes it")
                } else if from_fp.is_none() || to_fp.is_none() {
                    "the state fingerprint of an end is not fully known; the target recomputes it".to_string()
                } else {
                    "the state fingerprints of the two ends differ, and kept state never crosses fingerprints; the target recomputes it".to_string()
                },
            }
        };
        out.push(m);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_of_one_pool_names_it() {
        assert_eq!(pool_of_path("pools.a.settings.x").as_deref(), Some("a"));
        assert_eq!(pool_of_path("replicas.pools.b.at-least").as_deref(), Some("b"));
        assert_eq!(pool_of_path("route.starts-at"), None);
    }

    /// Mutation, measured: `most_run` counting units instead of replicas
    /// fails the first assertion; ties to the higher label fail the second.
    #[test]
    fn the_revision_a_pool_runs_is_the_one_most_of_its_replicas_run() {
        use pact_loader::serving::resolved::ObservedUnit;
        let u = |r: &str, n: i64| ObservedUnit {
            unit: "u".into(),
            revision: Some(r.into()),
            replicas: Some(n),
            ..ObservedUnit::default()
        };
        assert_eq!(most_run([u("a", 1), u("a", 1), u("b", 3)].iter()).as_deref(), Some("b"));
        assert_eq!(most_run([u("b", 2), u("a", 2)].iter()).as_deref(), Some("a"));
    }
}
