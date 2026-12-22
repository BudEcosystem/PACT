//! **L2–L4, R and O from the resolved deployment** (docs/102 §7.1, §7.2,
//! §7.6; plan §4.1). Owner: slice S1.
//!
//! Every element of the resolved deployment is re-expressed in the IR's one
//! node and hyperedge vocabulary, its id the resolved id (never a list
//! position), its op and level read from `spec/serving-ir.yaml` `spec-to-ir`:
//!
//! | Resolved | IR |
//! |---|---|
//! | the route | an L2 node (the `route` row, or the op the schema's `route` fields mostly name) |
//! | a scorer, admission, a caller class | L2 nodes (`route.chooses-by.*`, `route.admits`, `callers.*`); a scorer answered by an operator pool (`by-pool`) is realised by that pool |
//! | a work | an L3 node with its typed ports and their fingerprints; a work whose kind only an engine plugin lists is `plugin:<record>/<kind>` in the namespace `plugin:<record>` |
//! | a pool | an L3 node; its engine instance template an L4 unit node, its members L4 nodes, its settings attributes (neutral name, value, bound-at) |
//! | a keep, its tiers | L3 nodes |
//! | a route step; a fork, a join, rounds | `control` hyperedges (`route.then.*`, `.together`, `.waits-for`, `route.rounds.*`) |
//! | a derived edge, a written hand-off | `dataflow` hyperedges, with family, strength and completion |
//! | a unit's parallel axes | `collective` hyperedges |
//! | a pool's assignment onto a device class | a `within-domain` hyperedge pinning the pool and its unit to R |
//! | `shares-devices-with` | a `shares` hyperedge |
//! | `promises.*` | a `budget` hyperedge per promise; a promise field another one `needs-also` (the statistic) qualifies each budget instead |
//! | the cluster slice | R nodes: the cluster, its device classes, containment levels, storage and machines |
//! | the observed slice | `observed.*` attributes on unit nodes |
//!
//! and two lowerings, each `exact`, skipping nothing: the route to the works
//! it walks (L2 → L3), each pool to its unit and members (L3 → L4).
//!
//! **Every written row of the fields table has a holder** ([`Lower::holders`]):
//! the node, attribute or hyperedge its `spec-to-ir` row says (the longest
//! pattern that covers the path), a `decided.<path>` row the holder of
//! `<path>`, and a path no row covers the route — the deployment's entry. A
//! holder keeps the row under its `spec` attribute ([`SPEC_ATTR`]), so the IR
//! lifts back to the fields table, and through phase 2's lift to the merged
//! deployment (V16, [`crate::invariants::structure::lift`]); the build notes
//! the digest the spec lifts to ([`LIFT_NOTE`]).
//!
//! Nothing here names an engine, a target or a vendor, and no op is spelt in
//! Rust: an op is a row of the table, or what the schema's `kernel-op:` says.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::{CompletionFact, EndRef, FieldFact, ResolvedDeployment, ids};
use pact_schema::Ty;
use serde_json::{Map, Value, json};

use super::Inputs;
use crate::invariants::structure::{LIFT_NOTE, SPEC_ATTR};
use crate::ir::{
    self, Control, Direction, EdgeKind, Hyperedge, Ir, Level, Lowering, Node, NodeProvenance, Obligation, Port, SpecToIr, Status,
    interfaces_of,
};

// The spec patterns the resolved deployment's elements stand at (rows of
// `spec/serving-ir.yaml` `spec-to-ir`, or, for the route and the cluster,
// paths of the schema's `deployment` group).
pub(crate) const WORK: &str = "work.*";
pub(crate) const POOL: &str = "pools.*";
pub(crate) const UNIT: &str = "pools.*.unit";
pub(crate) const MEMBER: &str = "pools.*.unit.members.*";
pub(crate) const KEEP: &str = "keeps.*";
pub(crate) const TIER: &str = "keeps.*.tiers.*";
pub(crate) const CHOOSER: &str = "route.chooses-by.*";
pub(crate) const ADMITS: &str = "route.admits";
pub(crate) const CALLER: &str = "callers.*";
pub(crate) const ROUTE: &str = "route";
pub(crate) const CLUSTER: &str = "cluster";
const STEP: &str = "route.then.*";
const FORK: &str = "route.then.*.together";
const JOIN: &str = "route.then.*.waits-for";
const ROUND: &str = "route.rounds.*";
const HAND_OFF: &str = "hand-offs.*";
const KEEP_TOGETHER: &str = "pools.*.runs-on.keep-together";
const SHARES: &str = "pools.*.runs-on.shares-devices-with";
const PROMISE: &str = "promises.*";

/// The attribute an O node names the declared node it observes by (its id).
pub const OBSERVES_ATTR: &str = "observes";

pub use crate::invariants::structure::LEAF_ATTR;

/// The `spec-to-ir` table, read once per build.
pub(crate) struct Table {
    rows: Vec<SpecToIr>,
}

impl Table {
    pub(crate) fn read() -> Table {
        Table { rows: ir::spec_to_ir() }
    }

    /// The level and op of the node row written at exactly `pattern`.
    fn node(&self, pattern: &str) -> Option<(Level, String)> {
        self.rows.iter().find(|r| r.spec == pattern && r.op.is_some()).and_then(|r| Some((r.level?, r.op.clone()?)))
    }

    /// The edge kind (and control word) of the edge row at `pattern`.
    fn edge(&self, pattern: &str) -> Option<(EdgeKind, Option<Control>)> {
        self.rows.iter().find(|r| r.spec == pattern && r.edge.is_some()).and_then(|r| Some((r.edge?, r.control)))
    }

    /// The row a path is: the longest pattern that covers it, the first
    /// written between equals (as [`ir::spec_row`]).
    fn row(&self, path: &str) -> Option<&SpecToIr> {
        let mut best: Option<&SpecToIr> = None;
        for r in &self.rows {
            if r.matches(path) && best.is_none_or(|b| r.len() > b.len()) {
                best = Some(r);
            }
        }
        best
    }
}

/// The op a node at a top-level field of the deployment is when the table
/// has no row for it: the first `kernel-op:` its field in the schema names,
/// or — for a group field that names none — the op most of the group's own
/// fields name (the first named wins a tie).
fn schema_op(cat: &Catalogue, field: &str) -> Option<String> {
    let f = cat.schema.group("deployment")?.fields.iter().find(|f| f.name == field)?;
    if let Some(op) = f.kernel_ops.first() {
        return Some(op.clone());
    }
    let Ty::Group(g) = &f.ty else {
        return None;
    };
    let mut counts: Vec<(String, usize)> = Vec::new();
    for inner in &cat.schema.group(g)?.fields {
        if let Some(op) = inner.kernel_ops.first() {
            match counts.iter_mut().find(|(o, _)| o == op) {
                Some((_, n)) => *n += 1,
                None => counts.push((op.clone(), 1)),
            }
        }
    }
    let mut best: Option<(String, usize)> = None;
    for (op, n) in counts {
        if best.as_ref().is_none_or(|(_, b)| n > *b) {
            best = Some((op, n));
        }
    }
    best.map(|(op, _)| op)
}

/// The captures of `pattern`'s `*`s in `path`, in order.
fn captures(pattern: &str, path: &str) -> Vec<String> {
    pattern.split('.').zip(path.split('.')).filter(|(p, _)| *p == "*").map(|(_, s)| s.to_string()).collect()
}

/// `path` with its first `n` segments taken off.
fn tail(path: &str, n: usize) -> String {
    path.split('.').skip(n).collect::<Vec<_>>().join(".")
}

/// The JSON of a value that may be missing, dropping nothing.
fn opt<T: serde::Serialize>(v: &Option<T>) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// Insert `value` under `key` unless it is null or an empty list.
fn put(attrs: &mut BTreeMap<String, Value>, key: &str, value: Value) {
    let empty = value.is_null() || value.as_array().is_some_and(Vec::is_empty) || value.as_object().is_some_and(Map::is_empty);
    if !empty {
        attrs.insert(key.to_string(), value);
    }
}

/// The lowering builder for one deployment.
pub(crate) struct Lower<'a> {
    pub(crate) d: &'a str,
    pub(crate) rd: &'a ResolvedDeployment,
    pub(crate) table: Table,
    nodes: BTreeSet<String>,
    edges: BTreeSet<String>,
}

impl<'a> Lower<'a> {
    /// The builder over `rd`, knowing the nodes and edges `ir` already holds.
    pub(crate) fn new(rd: &'a ResolvedDeployment, ir: &Ir) -> Lower<'a> {
        Lower {
            d: rd.deployment.as_str(),
            rd,
            table: Table::read(),
            nodes: ir.nodes.iter().map(|n| n.id.clone()).collect(),
            edges: ir.hyperedges.iter().map(|h| h.id.clone()).collect(),
        }
    }

    fn route_id(&self) -> String {
        ids::route(self.d)
    }

    /// The id of the node of node-row `pattern` that `captured` names.
    pub(crate) fn instance(&self, pattern: &str, captured: &[String]) -> Option<String> {
        let c = |i: usize| captured.get(i).map(String::as_str);
        let d = self.d;
        Some(match pattern {
            WORK => ids::work(d, c(0)?),
            POOL => ids::pool(d, c(0)?),
            UNIT => ids::unit(d, c(0)?),
            MEMBER => ids::member(d, c(0)?, c(1)?),
            KEEP => ids::keep(d, c(0)?),
            TIER => ids::tier(d, c(0)?, c(1)?),
            CHOOSER => ids::chooser(d, c(0)?),
            ADMITS => ids::admission(d),
            CALLER => ids::node(d, &[("caller", c(0)?)]),
            ROUTE => ids::route(d),
            CLUSTER => self.rd.cluster.id.clone(),
            other => {
                let mut i = 0;
                let filled: Vec<String> = other
                    .split('.')
                    .map(|s| {
                        if s == "*" {
                            i += 1;
                            captured.get(i - 1).cloned().unwrap_or_default()
                        } else {
                            s.to_string()
                        }
                    })
                    .collect();
                format!("{}#{}", ids::encode(d), ids::encode(&filled.join(".")))
            }
        })
    }

    /// Every node of node-row `pattern` the IR holds, with the first `fixed`
    /// of its `*`s given.
    fn instances(&self, pattern: &str, fixed: &[String]) -> Vec<String> {
        let want = |id: &String| self.nodes.contains(id);
        let one = |c: Vec<String>| self.instance(pattern, &c).filter(want).into_iter().collect::<Vec<_>>();
        let stars = pattern.split('.').filter(|s| *s == "*").count();
        if fixed.len() >= stars {
            return one(fixed.to_vec());
        }
        let rd = self.rd;
        let names: Vec<Vec<String>> = match pattern {
            WORK => rd.works.iter().map(|w| vec![w.name.clone()]).collect(),
            POOL | UNIT => rd.pools.iter().map(|p| vec![p.name.clone()]).collect(),
            MEMBER => rd.pools.iter().flat_map(|p| p.unit.members.iter().map(|m| vec![p.name.clone(), m.name.clone()])).collect(),
            KEEP => rd.keeps.iter().map(|k| vec![k.name.clone()]).collect(),
            TIER => rd.keeps.iter().flat_map(|k| k.tiers.iter().map(|t| vec![k.name.clone(), t.name.clone()])).collect(),
            CHOOSER => rd.route.choosers.iter().map(|c| vec![c.scorer.clone()]).collect(),
            _ => Vec::new(),
        };
        names.into_iter().filter(|n| n.starts_with(fixed)).flat_map(one).collect()
    }

    /// The hyperedges of edge-row `pattern` the path `path` is held by.
    fn edge_instances(&self, pattern: &str, path: &str) -> Vec<String> {
        let c = captures(pattern, path);
        let d = self.d;
        let step = |key: &str| key.split_once("->").map(|(a, b)| ids::step(d, a, b));
        let ids: Vec<String> = match pattern {
            STEP => c.first().and_then(|k| step(k)).into_iter().collect(),
            FORK => c.first().and_then(|k| step(k)).map(|s| format!("{s}/together")).into_iter().collect(),
            JOIN => c.first().and_then(|k| step(k)).map(|s| format!("{s}/waits-for")).into_iter().collect(),
            ROUND => c.first().map(|w| ids::round(d, w)).into_iter().collect(),
            HAND_OFF => c.first().map(|h| ids::hand_off(d, h)).into_iter().collect(),
            KEEP_TOGETHER => c
                .first()
                .and_then(|p| self.rd.pool(p))
                .map(|p| p.assignment.iter().map(|a| a.id.clone()).collect())
                .unwrap_or_default(),
            SHARES => c.first().map(|p| format!("{}/shares-devices-with", ids::pool(d, p))).into_iter().collect(),
            PROMISE => {
                let word = c.first().cloned().unwrap_or_default();
                if promise_qualifiers().contains(&word) {
                    self.edges.iter().filter(|e| e.starts_with(&promise_prefix(d))).cloned().collect()
                } else {
                    vec![promise_id(d, &word)]
                }
            }
            _ => Vec::new(),
        };
        ids.into_iter().filter(|i| self.edges.contains(i)).collect()
    }

    /// The node (or nodes) and hyperedges holding the fields-table row at
    /// `path`, with the attribute (name, key) it is filed under when its row
    /// is an attribute row. Never empty while the IR holds the route.
    pub(crate) fn holders(&self, path: &str) -> (Vec<String>, Option<(String, String)>) {
        let fallback = || (vec![self.route_id()].into_iter().filter(|r| self.nodes.contains(r)).collect::<Vec<_>>(), None);
        let Some(row) = self.table.row(path) else {
            return fallback();
        };
        if row.choice {
            return match self.decided_key(path) {
                Some(key) => {
                    let (held, _) = self.holders(&key);
                    if held.is_empty() { fallback() } else { (held, None) }
                }
                None => fallback(),
            };
        }
        let c = captures(&row.spec, path);
        if row.op.is_some() {
            let held = self.instances(&row.spec, &c);
            return if held.is_empty() { fallback() } else { (held, None) };
        }
        if let (Some(attr), Some(of)) = (&row.attr, &row.of) {
            let stars = of.split('.').filter(|s| *s == "*").count().min(c.len());
            let held = self.instances(of, &c[..stars]);
            let mut key: Vec<String> = c[stars..].to_vec();
            let rest = tail(path, row.len());
            if !rest.is_empty() {
                key.push(rest);
            }
            return if held.is_empty() { fallback() } else { (held, Some((attr.clone(), key.join(".")))) };
        }
        if row.edge.is_some() {
            let held = self.edge_instances(&row.spec, path);
            return if held.is_empty() { fallback() } else { (held, None) };
        }
        fallback()
    }

    /// The path a `decided.<path>.<field>` row decides: the longest row of
    /// the fields table carrying a decision that the rest starts with.
    fn decided_key(&self, path: &str) -> Option<String> {
        let rest = path.strip_prefix("decided.")?;
        self.rd
            .fields
            .iter()
            .filter(|f| f.decided.is_some() && (rest == f.path || rest.starts_with(&format!("{}.", f.path))))
            .map(|f| f.path.clone())
            .max_by_key(String::len)
    }
}

/// `<d>#promise/`.
fn promise_prefix(d: &str) -> String {
    format!("{}#promise/", ids::encode(d))
}

fn promise_id(d: &str, word: &str) -> String {
    format!("{}{}", promise_prefix(d), ids::encode(word))
}

/// The promise fields another promise field `needs-also`: they qualify a
/// promise (the statistic it holds at) rather than make one. Read from the
/// compiled-in schema's `deployment.promises` group.
fn promise_qualifiers() -> BTreeSet<String> {
    use std::sync::OnceLock;
    static Q: OnceLock<BTreeSet<String>> = OnceLock::new();
    Q.get_or_init(|| {
        let mut d = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(pact_loader::serving::lock::SPEC_SCHEMA, &mut d);
        let group = schema.group("deployment").and_then(|g| g.fields.iter().find(|f| f.name == "promises")).and_then(|f| match &f.ty {
            Ty::Group(g) => schema.group(g),
            _ => None,
        });
        group.map(|g| g.fields.iter().flat_map(|f| f.needs_also.iter().cloned()).collect()).unwrap_or_default()
    })
    .clone()
}

/// A node at `level` with `op`, its status from the level table, its
/// interfaces from the op table, its namespace from its op.
fn node(id: &str, level: Level, op: &str) -> Node {
    let namespace = match ir::plugin_op(op) {
        Some((record, _)) => format!("plugin:{record}"),
        None => "serving".to_string(),
    };
    let mut n = Node::new(id, level, namespace, op, level.status().unwrap_or(Status::Declared));
    n.interfaces = interfaces_of(op);
    n
}

/// Where a resolved element was written, as the IR says it.
fn provenance(rd: &ResolvedDeployment, p: &pact_loader::serving::resolved::Provenance) -> NodeProvenance {
    let package = rd
        .packages
        .iter()
        .find(|u| format!("{}@{}", u.name, u.version) == p.origin)
        .map(|u| format!("{}@{}{}", u.name, u.version, u.digest.as_deref().map(|d| format!("#{d}")).unwrap_or_default()));
    NodeProvenance { spec: p.at.clone(), package, reference: None, observed: None }
}

fn end_id(d: &str, e: &EndRef) -> String {
    match e.kind.as_str() {
        "keep" => ids::keep(d, &e.name),
        "member" => match e.name.split_once('/') {
            Some((p, m)) => ids::member(d, p, m),
            None => ids::pool(d, &e.name),
        },
        _ => ids::pool(d, &e.name),
    }
}

/// The version a plugin record's namespace is written at: the version of
/// the ops it adds ([`crate::ir::plugin_ops_version`]), never its build.
fn plugin_version(cat: &Catalogue, record: &str) -> u32 {
    crate::ir::plugin_ops_version(cat, record)
}

pub(crate) fn build(inputs: &Inputs, ir: &mut Ir) {
    let rd = inputs.deployment;
    let d = rd.deployment.as_str();
    let cat = &inputs.catalogue;
    let table = Table::read();
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges: Vec<Hyperedge> = Vec::new();

    // L2: the route, its scorers, admission and caller classes.
    let route_op = table.node(ROUTE).map(|(_, op)| op).or_else(|| schema_op(cat, ROUTE));
    let route_level = table.node(ROUTE).map_or(Level::L2, |(l, _)| l);
    if let Some(op) = &route_op {
        let r = &rd.route;
        let mut n = node(&r.id, route_level, op);
        put(&mut n.attrs, "api", opt(&r.api));
        put(&mut n.attrs, "starts-at", opt(&r.starts_at));
        put(&mut n.attrs, "also-starts-at", json!(r.also_starts_at));
        put(&mut n.attrs, "answers-from", opt(&r.answers_from));
        put(&mut n.attrs, "when-the-picker-is-down", opt(&r.picker_fallback));
        put(&mut n.attrs, "turns-at-most", opt(&r.turns_at_most));
        put(&mut n.attrs, "sticks-by", opt(&r.sticks_by));
        // V14: what the route answers is a model's answer when a pool of
        // the deployment loads one (origin labels propagate across every
        // `realised-by`, so a served call lowered onto it keeps its label).
        if rd.pools.iter().any(|p| !p.models.is_empty()) {
            n.origin = vec![super::upper::MODEL_ORIGIN.to_string()];
        }
        n.provenance = provenance(rd, &r.provenance);
        nodes.push(n);
    }
    if let Some((level, op)) = table.node(CHOOSER) {
        for c in &rd.route.choosers {
            let mut n = node(&c.id, level, &op);
            n.kind = Some(c.scorer.clone());
            put(&mut n.attrs, "weight", opt(&c.weight));
            put(&mut n.attrs, "keeps", opt(&c.keeps));
            put(&mut n.attrs, "at", opt(&c.at));
            put(&mut n.attrs, "record", opt(&c.record));
            put(&mut n.attrs, "record-build", opt(&c.record_build));
            let by_pool = rd.field(&format!("route.chooses-by.{}.by-pool", c.scorer)).and_then(|f| f.value.as_str()).map(str::to_string);
            let by_pool = by_pool.as_ref().filter(|p| rd.pool(p).is_some()).map(|p| ids::pool(d, p));
            if by_pool.is_none() {
                n.attrs.insert(LEAF_ATTR.into(), json!("the route's picker scores it; no pool of the deployment answers it"));
            }
            put(&mut n.attrs, "by-pool", opt(&by_pool));
            nodes.push(n);
        }
    }
    if let (Some((level, op)), Some(a)) = (table.node(ADMITS), &rd.route.admission) {
        let mut n = node(&a.id, level, &op);
        put(&mut n.attrs, "memory-under", opt(&a.memory_under));
        put(&mut n.attrs, "queued-at-most", opt(&a.queued_at_most));
        put(&mut n.attrs, "sessions-at-most", opt(&a.sessions_at_most));
        n.attrs.insert(LEAF_ATTR.into(), json!("the route admits or holds a request before any work runs; nothing below realises it"));
        nodes.push(n);
    }
    if let Some((level, op)) = table.node(CALLER) {
        let classes: BTreeSet<String> =
            rd.fields.iter().filter_map(|f| f.path.strip_prefix("callers.")).filter_map(|r| r.split('.').next()).map(str::to_string).collect();
        for class in classes {
            let mut n = node(&ids::node(d, &[("caller", &class)]), level, &op);
            n.kind = Some(class);
            n.attrs.insert(LEAF_ATTR.into(), json!("a class of callers the route tells apart; nothing below realises it"));
            nodes.push(n);
        }
    }

    // L3: works, with their ports; a work only an engine plugin lists is
    // that plugin's op.
    if let Some((level, op)) = table.node(WORK) {
        for w in &rd.works {
            let plugin = w.kind.as_ref().and_then(|kind| {
                w.pools.iter().filter_map(|p| rd.pool(p)).find_map(|p| {
                    p.engine.tokens.iter().find(|t| t.section == "work-kinds" && &t.name == kind).and_then(|t| t.plugin.clone())
                })
            });
            let op = match (&plugin, &w.kind) {
                (Some(record), Some(kind)) => format!("plugin:{record}/{kind}"),
                _ => op.clone(),
            };
            if let Some(record) = &plugin {
                ir.versions.namespaces.insert(format!("plugin:{record}"), plugin_version(cat, record));
            }
            let mut n = node(&w.id, level, &op);
            n.kind = w.kind.clone();
            n.answers = Some(w.answers.clone());
            put(&mut n.attrs, "counted-in", opt(&w.counted_in));
            put(&mut n.attrs, "hands-on-every", json!(w.hands_on_every));
            put(&mut n.attrs, "answers-written", opt(&w.answers_written));
            put(&mut n.attrs, "model", opt(&w.model));
            put(&mut n.attrs, "uses-part", opt(&w.uses_part));
            put(&mut n.attrs, "pools", json!(w.pools.iter().map(|p| ids::pool(d, p)).collect::<Vec<_>>()));
            // V14: a work on a pool that loads a model writes a model's
            // answer; an operator pool's work (no model) carries no label.
            if w.pools.iter().filter_map(|p| rd.pool(p)).any(|p| !p.models.is_empty()) {
                n.origin = vec![super::upper::MODEL_ORIGIN.to_string()];
            }
            n.ports = w
                .ports
                .iter()
                .map(|p| {
                    let direction = match p.direction {
                        Some(pact_loader::serving::resolved::Direction::In) => Direction::In,
                        _ => Direction::Out,
                    };
                    Port {
                        name: format!("{}/{}", direction.word(), p.payload),
                        direction,
                        payload: p.payload.clone(),
                        cadence: Some(p.cadence.clone()),
                        attrs: p.attributes.clone(),
                        fingerprint: p.fingerprint.clone(),
                    }
                })
                .collect();
            n.provenance = provenance(rd, &w.provenance);
            nodes.push(n);
        }
    }

    // L3 pools and L4 units and members, with the lowering between.
    let pool_row = table.node(POOL);
    let unit_row = table.node(UNIT);
    let member_row = table.node(MEMBER);
    for p in &rd.pools {
        if let Some((level, op)) = &pool_row {
            let mut n = node(&p.id, *level, op);
            put(&mut n.attrs, "engine", json!(p.engine.name));
            put(&mut n.attrs, "engine-build", opt(&p.engine.build));
            put(&mut n.attrs, "engine-kind", json!(p.engine.kind));
            put(&mut n.attrs, "models", json!(p.models));
            put(&mut n.attrs, "can-run", json!(p.can_run));
            put(&mut n.attrs, "runs", json!(p.runs));
            if p.outside {
                put(&mut n.attrs, "outside", json!(true));
            }
            let tokens: Map<String, Value> = p
                .engine
                .tokens
                .iter()
                .map(|t| (format!("{}.{}", t.section, t.name), json!({"basis": t.basis, "exposure": t.exposure, "plugin": t.plugin})))
                .collect();
            put(&mut n.attrs, "tokens", Value::Object(tokens));
            put(&mut n.attrs, "plugins", json!(p.engine.plugins));
            n.provenance = provenance(rd, &p.provenance);
            nodes.push(n);
        }
        if let Some((level, op)) = &unit_row {
            let u = &p.unit;
            let mut n = node(&u.id, *level, op);
            put(&mut n.attrs, "engine", json!(p.engine.name));
            put(&mut n.attrs, "pods", json!(u.pods));
            put(&mut n.attrs, "devices-per-pod", json!(u.devices_per_pod));
            put(&mut n.attrs, "parallel", json!(u.parallel));
            put(&mut n.attrs, "in-step", opt(&u.in_step));
            put(&mut n.attrs, "fails-as", opt(&u.fails_as));
            put(&mut n.attrs, "nesting", json!(u.nesting));
            put(&mut n.attrs, "work-kinds", json!(p.engine.work_kinds));
            let settings: Map<String, Value> = p
                .engine
                .settings
                .iter()
                .map(|s| (s.neutral.clone(), json!({"value": s.value, "bound-at": s.bound_at, "lossy": s.lossy})))
                .collect();
            put(&mut n.attrs, "settings", Value::Object(settings));
            // V14: a unit of a pool that loads a model computes a model's
            // answer, as the works it runs do.
            if !p.models.is_empty() {
                n.origin = vec![super::upper::MODEL_ORIGIN.to_string()];
            }
            if p.models.is_empty() {
                n.attrs.insert(LEAF_ATTR.into(), json!("an operator pool's unit loads no model, so no model as computed is below it"));
            }
            n.provenance = provenance(rd, &p.provenance);
            nodes.push(n);
            if let Some((level, op)) = &member_row {
                for m in &u.members {
                    let mut n = node(&m.id, *level, op);
                    n.kind = Some(m.name.clone());
                    n.attrs.insert(LEAF_ATTR.into(), json!("a member of its unit: the unit's lowering realises the model it computes a part of"));
                    put(&mut n.attrs, "runs", json!(m.runs));
                    put(&mut n.attrs, "pods", json!(m.pods));
                    put(&mut n.attrs, "devices-per-pod", json!(m.devices_per_pod));
                    put(&mut n.attrs, "parallel", json!(m.parallel));
                    put(&mut n.attrs, "cadence", opt(&m.cadence));
                    nodes.push(n);
                }
            }
            if pool_row.is_some() {
                let mut to = vec![u.id.clone()];
                if member_row.is_some() {
                    to.extend(u.members.iter().map(|m| m.id.clone()));
                }
                ir.lowerings.push(Lowering::new(format!("{}>>{}", p.id, level.word()), p.id.clone(), to, Obligation::Exact));
            }
        }
        // A collective per parallel axis a unit spans more than one device of.
        for (axis, size) in &p.unit.parallel {
            if *size <= 1 {
                continue;
            }
            let mut h = Hyperedge::new(format!("{}/collective/{}", p.unit.id, ids::encode(axis)), EdgeKind::Collective);
            let mut members = vec![p.unit.id.clone()];
            members.extend(p.unit.members.iter().map(|m| m.id.clone()));
            h.pins.insert("members".into(), members);
            h.level = Some(Level::L4);
            put(&mut h.attrs, "axis", json!(axis));
            put(&mut h.attrs, "size", json!(size));
            let derived = rd.edges.iter().find(|e| e.family == "unit" && e.from.name == p.name && e.payload.as_deref() == Some(axis.as_str()));
            if let Some(e) = derived {
                put(&mut h.attrs, "edge", json!(e.id));
                h.cadence = e.cadence.clone();
            }
            edges.push(h);
        }
    }

    // L3 keeps and their tiers.
    let keep_row = table.node(KEEP);
    let tier_row = table.node(TIER);
    for k in &rd.keeps {
        if let Some((level, op)) = &keep_row {
            let mut n = node(&k.id, *level, op);
            n.kind = k.kind.clone();
            put(&mut n.attrs, "forgets-by", opt(&k.forgets_by));
            put(&mut n.attrs, "forgets-after", opt(&k.forgets_after));
            put(&mut n.attrs, "found-by", opt(&k.found_by));
            put(&mut n.attrs, "valid-while", json!(k.valid_while));
            put(&mut n.attrs, "shared-as", opt(&k.shared_as));
            put(&mut n.attrs, "packed-as", opt(&k.packed_as));
            put(&mut n.attrs, "kept-apart-by", opt(&k.kept_apart_by));
            put(&mut n.attrs, "home", opt(&k.home.as_ref().map(|h| ids::pool(d, h))));
            put(&mut n.attrs, "stale-at-most", opt(&k.stale_at_most));
            n.attrs.insert(LEAF_ATTR.into(), json!("what is kept is held on the devices of the pools that write it; the keep is no compute to lower"));
            n.provenance = provenance(rd, &k.provenance);
            nodes.push(n);
        }
        if let Some((level, op)) = &tier_row {
            for t in &k.tiers {
                let mut n = node(&t.id, *level, op);
                n.kind = Some(t.name.clone());
                put(&mut n.attrs, "medium", opt(&t.medium));
                put(&mut n.attrs, "scope", opt(&t.scope));
                put(&mut n.attrs, "holds", opt(&t.holds));
                put(&mut n.attrs, "store", opt(&t.store));
                n.attrs.insert(LEAF_ATTR.into(), json!("a tier of a keep: a place things are kept, no compute to lower"));
                nodes.push(n);
            }
        }
    }

    // R: the cluster slice.
    let cluster_row = table.node(CLUSTER).or_else(|| schema_op(cat, CLUSTER).map(|op| (Level::R, op)));
    if let (Some((level, op)), false) = (&cluster_row, rd.cluster.id.is_empty()) {
        let c = &rd.cluster;
        let mut n = node(&c.id, *level, op);
        n.kind = Some("cluster".into());
        put(&mut n.attrs, "name", json!(c.name));
        put(&mut n.attrs, "region", opt(&c.region));
        put(&mut n.attrs, "sharing", json!(c.sharing));
        put(&mut n.attrs, "over", json!(c.over));
        if let Some(p) = &c.profile {
            put(&mut n.attrs, "profile", json!({"name": p.name, "runs": p.runs, "refuses-exposure": p.refuses_exposure}));
        }
        nodes.push(n);
        for class in &c.classes {
            let mut n = node(&class.id, *level, op);
            n.kind = Some("device-class".into());
            put(&mut n.attrs, "name", json!(class.name));
            put(&mut n.attrs, "device", opt(&class.kind));
            put(&mut n.attrs, "per-node", opt(&class.per_node));
            put(&mut n.attrs, "scale-up", opt(&class.scale_up));
            put(&mut n.attrs, "memory", opt(&class.memory));
            put(&mut n.attrs, "host-memory", opt(&class.host_memory));
            put(&mut n.attrs, "facts", json!(class.facts));
            nodes.push(n);
        }
        for l in &c.levels {
            let mut n = node(&l.id, *level, op);
            n.kind = Some("containment-level".into());
            put(&mut n.attrs, "name", json!(l.name));
            put(&mut n.attrs, "contains", json!(l.contains));
            nodes.push(n);
        }
        for s in &c.storage {
            let mut n = node(&s.id, *level, op);
            n.kind = Some("storage".into());
            put(&mut n.attrs, "name", json!(s.name));
            put(&mut n.attrs, "storage", opt(&s.kind));
            put(&mut n.attrs, "holds", json!(s.holds));
            nodes.push(n);
        }
        for m in &c.machines {
            let mut n = node(&m.id, *level, op);
            n.kind = Some("machine".into());
            put(&mut n.attrs, "name", json!(m.name));
            put(&mut n.attrs, "class", opt(&m.class));
            put(&mut n.attrs, "devices", opt(&m.devices));
            nodes.push(n);
        }
    }

    // Control: route steps, their forks and joins, rounds.
    if let Some((kind, control)) = table.edge(STEP) {
        for s in &rd.route.steps {
            let mut h = Hyperedge::new(s.id.clone(), kind);
            h.control = control;
            h.pins.insert("from".into(), vec![ids::work(d, &s.from)]);
            h.pins.insert("to".into(), vec![ids::work(d, &s.to)]);
            h.cadence = Some(s.cadence.clone());
            h.level = Some(route_level);
            put(&mut h.attrs, "carries", opt(&s.carries));
            put(&mut h.attrs, "likely", opt(&s.likely));
            put(&mut h.attrs, "returns", opt(&s.returns));
            put(&mut h.attrs, "bills", opt(&s.bills));
            put(&mut h.attrs, "walked", json!(s.walked));
            for (pattern, suffix) in [(FORK, "together"), (JOIN, "waits-for")] {
                let Some((kind, control)) = table.edge(pattern) else {
                    continue;
                };
                let prefix = format!("route.then.{}->{}.{suffix}", s.from, s.to);
                let rows: Vec<&FieldFact> = rd.fields.iter().filter(|f| f.path == prefix || f.path.starts_with(&format!("{prefix}."))).collect();
                if rows.is_empty() {
                    continue;
                }
                let mut fork = Hyperedge::new(format!("{}/{suffix}", s.id), kind);
                fork.control = control;
                fork.pins = h.pins.clone();
                fork.cadence = h.cadence.clone();
                fork.level = h.level;
                edges.push(fork);
            }
            edges.push(h);
        }
    }
    if let Some((kind, control)) = table.edge(ROUND) {
        for r in &rd.route.rounds {
            let mut h = Hyperedge::new(r.id.clone(), kind);
            h.control = control;
            h.pins.insert("body".into(), vec![ids::work(d, &r.work)]);
            h.level = Some(route_level);
            put(&mut h.attrs, "at-most", json!(r.at_most));
            edges.push(h);
        }
    }

    // Dataflow: written hand-offs and the derived edges, with completions.
    let end = |name: &Option<String>| -> Vec<String> {
        name.iter()
            .map(|n| if rd.keeps.iter().any(|k| &k.name == n) { ids::keep(d, n) } else { ids::pool(d, n) })
            .collect()
    };
    if let Some((kind, control)) = table.edge(HAND_OFF) {
        for o in &rd.hand_offs {
            let mut h = Hyperedge::new(o.id.clone(), kind);
            h.control = control;
            h.family = rd.edges.iter().find(|e| e.completion == Some(CompletionFact::Written(o.name.clone()))).map(|e| e.family.clone());
            h.pins.insert("src".into(), end(&o.from));
            h.pins.insert("dst".into(), end(&o.to));
            // A hand-off inside one pool (`within:`) is between the unit's
            // members: pinned to that pool's unit and members, by id.
            if let Some(p) = o.within.as_deref().and_then(|w| rd.pool(w)) {
                let mut inside = vec![p.unit.id.clone()];
                inside.extend(p.unit.members.iter().map(|m| m.id.clone()));
                h.pins.insert("within".into(), inside);
            }
            h.cadence = o.every.clone();
            h.level = Some(Level::L3);
            put(&mut h.attrs, "carries", opt(&o.carries));
            put(&mut h.attrs, "within", opt(&o.within.as_ref().filter(|w| rd.pool(w).is_some()).map(|w| ids::pool(d, w)).or_else(|| o.within.clone())));
            put(&mut h.attrs, "over", json!(o.over));
            put(&mut h.attrs, "protocol", opt(&o.protocol));
            put(&mut h.attrs, "how", opt(&o.how));
            put(&mut h.attrs, "on-failure", opt(&o.on_failure));
            put(&mut h.attrs, "packed-as", opt(&o.packed_as));
            put(&mut h.attrs, "link-class", opt(&o.link_class));
            put(&mut h.attrs, "stale-at-most", opt(&o.stale_at_most));
            h.provenance = provenance(rd, &o.provenance);
            edges.push(h);
        }
    }
    for e in &rd.edges {
        let mut h = Hyperedge::new(e.id.clone(), EdgeKind::Dataflow);
        h.family = Some(e.family.clone());
        h.pins.insert("src".into(), vec![end_id(d, &e.from)]);
        h.pins.insert("dst".into(), vec![end_id(d, &e.to)]);
        let producers: BTreeSet<String> = e.steps.iter().map(|(a, _)| ids::work(d, a)).collect();
        let consumers: BTreeSet<String> = e.steps.iter().map(|(_, b)| ids::work(d, b)).collect();
        if !producers.is_empty() {
            h.pins.insert("producers".into(), producers.into_iter().collect());
            h.pins.insert("consumers".into(), consumers.into_iter().collect());
        }
        h.cadence = e.cadence.clone();
        h.level = Some(Level::L3);
        put(&mut h.attrs, "strength", json!(e.strength));
        put(&mut h.attrs, "payload", opt(&e.payload));
        let completion = match &e.completion {
            Some(CompletionFact::Written(n)) => json!({"written": ids::hand_off(d, n)}),
            Some(CompletionFact::RecordDefault(s)) => json!({"record-default": s}),
            None => Value::Null,
        };
        put(&mut h.attrs, "completion", completion);
        put(&mut h.attrs, "needs-completion", json!(e.needs_completion));
        put(&mut h.attrs, "walked", opt(&e.walked));
        put(&mut h.attrs, "compatible", json!(e.compatible.word()));
        if let Some(p) = &e.protocol {
            put(&mut h.attrs, "protocol", pact_loader::serving::resolved::json::protocol(p));
        }
        h.provenance = provenance(rd, &e.provenance);
        edges.push(h);
    }

    // R placement: each pool's members on each device class, within the
    // level its members are kept together at.
    let placement = table.edge(KEEP_TOGETHER).map_or(EdgeKind::WithinDomain, |(k, _)| k);
    let level_id = |name: &str| rd.cluster.levels.iter().find(|l| l.name == name).map(|l| l.id.clone());
    for p in &rd.pools {
        for a in &p.assignment {
            let mut h = Hyperedge::new(a.id.clone(), placement);
            h.pins.insert("members".into(), vec![p.id.clone(), p.unit.id.clone()]);
            if let Some(class) = rd.cluster.classes.iter().find(|c| c.name == a.class) {
                h.pins.insert("on".into(), vec![class.id.clone()]);
            }
            if let Some(l) = a.keep_together.as_deref().and_then(level_id) {
                h.pins.insert("within".into(), vec![l]);
            }
            put(&mut h.attrs, "class", json!(a.class));
            put(&mut h.attrs, "devices-per-member", json!(a.devices_per_member));
            put(&mut h.attrs, "machines-per-member", json!(a.machines_per_member));
            put(&mut h.attrs, "members-at-least", opt(&a.members_at_least));
            put(&mut h.attrs, "keep-together", opt(&a.keep_together));
            put(&mut h.attrs, "keep-together-mode", opt(&a.keep_together_mode));
            put(&mut h.attrs, "spread-over", opt(&a.spread_over));
            put(&mut h.attrs, "share", opt(&a.share));
            put(&mut h.attrs, "sharing", opt(&a.sharing));
            put(&mut h.attrs, "fit", json!(a.fit.verdict));
            edges.push(h);
        }
    }
    if let Some((kind, control)) = table.edge(SHARES) {
        for p in &rd.pools {
            let Some(f) = rd.field(&format!("pools.{}.runs-on.shares-devices-with", p.name)) else {
                continue;
            };
            let others: Vec<String> = match &f.value {
                Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                Value::String(s) => vec![s.clone()],
                _ => Vec::new(),
            };
            let mut h = Hyperedge::new(format!("{}/shares-devices-with", p.id), kind);
            h.control = control;
            let mut members = vec![p.id.clone()];
            members.extend(others.iter().filter(|o| rd.pool(o).is_some()).map(|o| ids::pool(d, o)));
            h.pins.insert("members".into(), members);
            edges.push(h);
        }
    }

    // Budgets: one per promise; a qualifier rides on each.
    if let Some((kind, control)) = table.edge(PROMISE) {
        let qualifiers = promise_qualifiers();
        let rows: Vec<&FieldFact> = rd.fields.iter().filter(|f| f.path.starts_with("promises.") && f.origin != "absent-means").collect();
        let words: BTreeSet<String> =
            rows.iter().filter_map(|f| f.path.strip_prefix("promises.")).filter_map(|w| w.split('.').next()).map(str::to_string).collect();
        let mut over = vec![rd.route.id.clone()];
        over.extend(rd.works.iter().map(|w| w.id.clone()));
        for w in words.iter().filter(|w| !qualifiers.contains(*w)) {
            let mut h = Hyperedge::new(promise_id(d, w), kind);
            h.control = control;
            h.pins.insert("over".into(), over.clone());
            put(&mut h.attrs, "promise", json!(w));
            for f in &rows {
                let key = f.path.trim_start_matches("promises.");
                if key == w || qualifiers.iter().any(|q| q == key) {
                    put(&mut h.attrs, key, f.value.clone());
                }
            }
            edges.push(h);
        }
    }

    // Lowerings: the route to the works it walks; a scorer answered by an
    // operator pool to that pool.
    if route_op.is_some() && !rd.works.is_empty() {
        let to: Vec<String> = rd.works.iter().map(|w| w.id.clone()).collect();
        let mut l = Lowering::new(format!("{}>>{}", rd.route.id, Level::L3.word()), rd.route.id.clone(), to, Obligation::Exact);
        // V14: the route answers from the work `answers-from` names.
        if let Some(w) = rd.route.answers_from.as_deref().filter(|w| rd.works.iter().any(|x| &x.name == w)) {
            l.answered_by = vec![ids::work(d, w)];
        }
        ir.lowerings.push(l);
    }
    // Each work to the unit (and members) of every pool it runs on: the
    // engine instances that compute it (L3 → L4, exact, skipping nothing).
    if let (Some(_), Some(_)) = (table.node(WORK), &unit_row) {
        for w in &rd.works {
            let pools: Vec<&pact_loader::serving::resolved::PoolNode> = w.pools.iter().filter_map(|p| rd.pool(p)).filter(|p| !p.outside).collect();
            if pools.is_empty() {
                continue;
            }
            let mut to = Vec::new();
            let mut units = Vec::new();
            for p in &pools {
                to.push(p.unit.id.clone());
                units.push(p.unit.id.clone());
                if member_row.is_some() {
                    to.extend(p.unit.members.iter().map(|m| m.id.clone()));
                }
            }
            let mut l = Lowering::new(format!("{}>>{}", w.id, Level::L4.word()), w.id.clone(), to, Obligation::Exact);
            l.answered_by = units;
            l.assumes.push(format!("the work runs on {}", pools.iter().map(|p| format!("'{}'", p.name)).collect::<Vec<_>>().join(", ")));
            ir.lowerings.push(l);
        }
    }
    for n in &nodes {
        if let Some(pool) = n.attrs.get("by-pool").and_then(Value::as_str) {
            ir.lowerings.push(Lowering::new(format!("{}>>{}", n.id, Level::L3.word()), n.id.clone(), vec![pool.to_string()], Obligation::Exact));
        }
    }

    // O: what a target said of each unit — one node per (unit, role,
    // revision) observed, beside the declared unit it observes (`observes`),
    // never folded into the unit's own attributes. A second entry for the
    // same (unit, role, revision) is the later word on it.
    let mut observed: Vec<(&pact_loader::serving::resolved::ObservedUnit, &str)> = Vec::new();
    if let Some(o) = &rd.observed {
        observed.extend(o.units.iter().map(|u| (u, "observe")));
    }
    if let Some(o) = inputs.observed {
        observed.extend(o.slice.units.iter().map(|u| (u, "observed")));
    }
    let mut o_nodes: BTreeMap<String, Node> = BTreeMap::new();
    for (u, source) in observed {
        let Some(declared) = nodes.iter().find(|n| n.id == u.unit) else {
            continue;
        };
        let role = u.role.clone().unwrap_or_else(|| "unit".to_string());
        let revision = u.revision.clone().unwrap_or_else(|| "unlabelled".to_string());
        let id = format!("{}/observed/{}@{}", u.unit, ids::encode(&role), ids::encode(&revision));
        let mut n = node(&id, Level::O, &declared.op);
        n.status = Level::O.status().unwrap_or(Status::Observed);
        n.kind = Some(role);
        put(&mut n.attrs, OBSERVES_ATTR, json!(u.unit));
        let mut set = |k: &str, v: Value| put(&mut n.attrs, k, v);
        set("revision", opt(&u.revision));
        set("role", opt(&u.role));
        set("mode", opt(&u.mode));
        set("drained", json!(u.drained));
        set("replicas", opt(&u.replicas));
        set("generation", opt(&u.generation));
        set("ready", opt(&u.ready));
        set("restarts", opt(&u.restarts));
        set("started-at", opt(&u.started_at));
        set("rotations", opt(&u.rotations));
        n.provenance.observed = Some(source.to_string());
        o_nodes.insert(id, n);
    }
    nodes.extend(o_nodes.into_values());

    ir.nodes.extend(nodes);
    ir.hyperedges.extend(edges);

    // Every written row of the fields table, on its holder.
    place(rd, ir);
}

/// File every written row of the fields table under its holders' `spec`
/// attribute (and an attribute row's attribute), every decision under its
/// holder's `decided`, and note the digest the spec lifts to.
fn place(rd: &ResolvedDeployment, ir: &mut Ir) {
    let low = Lower::new(rd, ir);
    let mut spec: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut attrs: BTreeMap<String, BTreeMap<String, Map<String, Value>>> = BTreeMap::new();
    let mut decided: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut written = Map::new();
    for f in rd.fields.iter().filter(|f| f.origin != "absent-means") {
        written.insert(f.path.clone(), f.value.clone());
        let (held, attr) = low.holders(&f.path);
        for id in &held {
            spec.entry(id.clone()).or_default().insert(f.path.clone(), f.value.clone());
            if let Some((name, key)) = &attr {
                attrs.entry(id.clone()).or_default().entry(name.clone()).or_default().insert(key.clone(), json!({"value": f.value, "bound-at": f.bound_at}));
            }
            if let Some(dec) = &f.decided {
                decided.entry(id.clone()).or_default().insert(f.path.clone(), dec.clone());
            }
        }
    }
    for n in &mut ir.nodes {
        if let Some(rows) = spec.remove(&n.id) {
            n.attrs.insert(SPEC_ATTR.into(), Value::Object(rows));
        }
        for (name, value) in attrs.remove(&n.id).unwrap_or_default() {
            n.attrs.entry(name).or_insert(Value::Object(value));
        }
        if let Some(d) = decided.remove(&n.id) {
            n.attrs.insert("decided".into(), Value::Object(d));
        }
    }
    for h in &mut ir.hyperedges {
        if let Some(rows) = spec.remove(&h.id) {
            h.attrs.insert(SPEC_ATTR.into(), Value::Object(rows));
        }
        if let Some(d) = decided.remove(&h.id) {
            h.attrs.insert("decided".into(), Value::Object(d));
        }
    }
    ir.notes.push(format!("{}{}", LIFT_NOTE, pact_loader::serving::resolved::json::digest_of(&Value::Object(written))));
}
