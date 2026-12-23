//! **The IR's structural invariants** (docs/102 §7.3, §7.4; plan §4.1).
//! Owner: slice S1.
//!
//! Checked over any IR, whoever made each part of it (the builder's steps,
//! a hand-built IR, a rewrite's result), never mended:
//!
//! | Rule | Refused when |
//! |---|---|
//! | `ir/a-lowering-that-cycles` | the `realised-by` relation has a cycle (one refusal per cycle, at its first node by id) |
//! | `ir/a-lowering-that-goes-up` | a lowering's target is not strictly below its source in lowering order ([`Level::lowers_to`]; R and O are never lowered into) |
//! | `ir/a-choice-with-no-legal-alternative` | a choice node none of whose alternatives — the chosen one included — is legal |
//! | `ir/a-lift-that-is-not-the-spec` (V16) | two holders of one fields-table row disagree, or the rows the IR holds ([`lift`]) are not the rows the builder noted the spec lifts to ([`LIFT_NOTE`]) |
//! | `ir/a-route-edge-finer-than-request-across-pools` (V17) | a `control` or `dataflow` hyperedge joins nodes of two or more pools at a cadence that may not cross pools |
//! | `ir/a-may-edge-with-no-completion` (V18) | a `dataflow` hyperedge of strength `may` that needs a completion has none |
//! | `ir/ports-that-do-not-meet` (V19) | on one `dataflow` hyperedge, a pinned producer has no out port for it or a pinned consumer no in port, or the two ports differ in payload or in an attribute both ends know — and no enforcer is pinned between; or an enforcer is pinned that is no node with an in port and an out port |
//! | `ir/a-lowering-of-nothing` | a lowering's `from`, or one of its `to`, is no node (or, for `to`, hyperedge) of the IR |
//! | `ir/a-skip-that-is-not-the-levels-between` | a lowering's `skipped` is not exactly the levels strictly between its `from` and the nearest node of its `to` |
//! | `ir/a-node-nothing-realises` | a node at L0–L5 that no lowering realises and that says no reason why ([`LEAF_ATTR`]): the relation is total, and a level skipped is recorded, never silent |
//! | `ir/a-hyperedge-that-pins-nothing` | a hyperedge whose pins name no node |
//!
//! V17 reads "finer than `request`" as the checker reads docs/102 §4.3
//! ([`pact_loader::serving::edges::crosses_pools`]): at or coarser than a
//! request an edge may cross pools, a `chunk` crosses as a stream edge, and
//! anything finer (`round`, `step`, `layer`) stays inside one unit. The order
//! of the words is the schema's (`work.hands-on-every`).
//!
//! V16 in full — the IR's L2–L4 lifted back, through phase 2's lift of the
//! fields table, to the merged deployment — needs the resolved deployment:
//! [`lifts_back`] compares the IR's rows with its fields table path by path.
//! Phase 2's lift turns the rows into the merged deployment
//! (`the_resolved_deployment_lifts_back_to_the_merged_spec`), so equal rows
//! lift to the same spec; nothing of that lift is forked here.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Map, Value};

use crate::Refusal;
use crate::ir::{
    A_CHOICE_WITH_NO_LEGAL_ALTERNATIVE, A_HYPEREDGE_THAT_PINS_NOTHING, A_LIFT_THAT_IS_NOT_THE_SPEC, A_LOWERING_OF_NOTHING, A_LOWERING_THAT_CYCLES,
    A_LOWERING_THAT_GOES_UP, A_MAY_EDGE_WITH_NO_COMPLETION, A_NODE_NOTHING_REALISES, A_ROUTE_EDGE_FINER_THAN_REQUEST_ACROSS_POOLS,
    A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN, Direction, EdgeKind, Hyperedge, Interface, Ir, Level, PORTS_THAT_DO_NOT_MEET, Port,
};

/// The attribute a node nothing realises says why under: what it is, and
/// why no level below holds it (docs/102 §7.3: a level skipped is recorded,
/// never left silent). Checked by [`totality`].
pub const LEAF_ATTR: &str = "leaf";

/// The attribute under which an L2–L4 node or hyperedge keeps the rows of
/// the resolved deployment's fields table it holds (`path → value`): what
/// the IR lifts back to the spec from (V16, [`lift`]). Only rows an author
/// or a package wrote are kept (`absent-means` rows are PACT's own and are
/// not lifted).
pub const SPEC_ATTR: &str = "spec";

/// The note the builder writes once, followed by the `sha256:` of the written
/// rows of the fields table (`path → value`), so an IR alone says what its
/// L2–L4 must lift back to.
pub const LIFT_NOTE: &str = "the spec lifts to ";

/// The digest the builder noted the spec lifts to ([`LIFT_NOTE`]), if it
/// noted one.
pub fn noted_lift(ir: &Ir) -> Option<&str> {
    ir.notes.iter().find_map(|n| n.strip_prefix(LIFT_NOTE))
}

/// The pools a node belongs to, by id: a pool (a `scalable` node) is its
/// own; a node whose id lies under a pool's (a unit, a member, an
/// assignment) is that pool's; a work runs on the pools its `pools`
/// attribute names. Sorted, once each.
pub fn pools_of(ir: &Ir, id: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    if let Some(n) = ir.node(id) {
        if n.interfaces.contains(&Interface::Scalable) {
            out.insert(n.id.clone());
        }
        if let Some(Value::Array(pools)) = n.attrs.get("pools") {
            out.extend(pools.iter().filter_map(Value::as_str).map(str::to_string));
        }
    }
    for p in ir.nodes.iter().filter(|p| p.interfaces.contains(&Interface::Scalable)) {
        if id.starts_with(&format!("{}/", p.id)) {
            out.insert(p.id.clone());
        }
    }
    out.into_iter().collect()
}

/// Every structural refusal of `ir`, in the order of the table above.
pub fn check(ir: &Ir) -> Vec<Refusal> {
    let mut out = lowerings(ir);
    out.extend(references(ir));
    out.extend(totality(ir));
    out.extend(pins(ir));
    out.extend(choices(ir));
    out.extend(lift_refusals(ir));
    out.extend(v17(ir));
    out.extend(v18(ir));
    out.extend(v19(ir));
    out
}

// ---------------------------------------------------------------------------
// Lowerings.

/// The lowering relation acyclic and strictly downward.
pub fn lowerings(ir: &Ir) -> Vec<Refusal> {
    let mut out = Vec::new();
    let mut lows: Vec<_> = ir.lowerings.iter().collect();
    lows.sort_by(|a, b| a.id.cmp(&b.id));
    for l in &lows {
        let Some(from) = ir.node(&l.from) else {
            continue;
        };
        let mut to: Vec<&String> = l.to.iter().collect();
        to.sort();
        for t in to {
            let Some(target) = ir.node(t) else {
                continue;
            };
            if !from.level.lowers_to(target.level) {
                out.push(
                    Refusal::new(
                        A_LOWERING_THAT_GOES_UP,
                        format!(
                            "The lowering '{}' says '{}' at {} is realised by '{}' at {}",
                            l.id,
                            from.id,
                            from.level.word(),
                            target.id,
                            target.level.word()
                        ),
                        format!("a node below {} in lowering order (L0 down to L6; R and O are never lowered into)", from.level.word()),
                        format!("{} is not below it", target.level.word()),
                        "Lower a node only into the levels beneath it; place on R with a within-domain or shares hyperedge.",
                    )
                    .on(l.id.clone()),
                );
            }
        }
    }
    // Cycles: every strongly connected set of more than one node, or a node
    // realised by itself.
    let mut graph: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for l in &lows {
        for t in &l.to {
            graph.entry(l.from.as_str()).or_default().insert(t.as_str());
        }
    }
    for cycle in cycles(&graph) {
        out.push(
            Refusal::new(
                A_LOWERING_THAT_CYCLES,
                format!("The lowerings of '{}' realise {} by itself, through {}", ir.deployment, cycle[0], cycle.join(" -> ")),
                "a realised-by relation with no cycle, each node realised only by nodes below it",
                format!("a cycle of {} node(s)", cycle.len()),
                "Take out the lowering that leads back up the cycle.",
            )
            .on(cycle[0].to_string()),
        );
    }
    out
}

/// The cycles of `graph`, each as its nodes from its smallest id in
/// order, once each, sorted.
fn cycles<'a>(graph: &BTreeMap<&'a str, BTreeSet<&'a str>>) -> Vec<Vec<&'a str>> {
    // Tarjan's strongly connected components, iterative over sorted keys.
    let mut nodes: BTreeSet<&str> = graph.keys().copied().collect();
    for to in graph.values() {
        nodes.extend(to.iter().copied());
    }
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();
    let mut low: BTreeMap<&str, usize> = BTreeMap::new();
    let mut on: BTreeSet<&str> = BTreeSet::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut out: Vec<Vec<&str>> = Vec::new();
    let mut next = 0usize;
    let empty = BTreeSet::new();
    for start in &nodes {
        if index.contains_key(start) {
            continue;
        }
        let mut work: Vec<(&str, Vec<&str>)> = vec![(start, graph.get(start).unwrap_or(&empty).iter().copied().collect())];
        index.insert(start, next);
        low.insert(start, next);
        next += 1;
        stack.push(start);
        on.insert(start);
        while let Some((v, rest)) = work.last_mut() {
            let v = *v;
            if let Some(w) = rest.pop() {
                if !index.contains_key(w) {
                    index.insert(w, next);
                    low.insert(w, next);
                    next += 1;
                    stack.push(w);
                    on.insert(w);
                    let mut succ: Vec<&str> = graph.get(w).unwrap_or(&empty).iter().copied().collect();
                    succ.reverse();
                    work.push((w, succ));
                } else if on.contains(w) {
                    let m = low[v].min(index[w]);
                    low.insert(v, m);
                }
                continue;
            }
            work.pop();
            if let Some((parent, _)) = work.last() {
                let m = low[parent].min(low[v]);
                low.insert(parent, m);
            }
            if low[v] == index[v] {
                let mut comp = Vec::new();
                while let Some(w) = stack.pop() {
                    on.remove(w);
                    comp.push(w);
                    if w == v {
                        break;
                    }
                }
                let self_loop = graph.get(v).is_some_and(|s| s.contains(v));
                if comp.len() > 1 || self_loop {
                    comp.sort();
                    out.push(comp);
                }
            }
        }
    }
    out.sort();
    out
}

/// Every lowering's `from` a node of the IR and every `to` a node or a
/// hyperedge of it; and its `skipped` exactly the levels strictly between
/// its `from` and the nearest node of its `to` (in lowering order).
pub fn references(ir: &Ir) -> Vec<Refusal> {
    let mut out = Vec::new();
    let mut lows: Vec<_> = ir.lowerings.iter().collect();
    lows.sort_by(|a, b| a.id.cmp(&b.id));
    for l in lows {
        let from = ir.node(&l.from);
        let mut missing: Vec<&String> = Vec::new();
        if from.is_none() {
            missing.push(&l.from);
        }
        let mut to: Vec<&String> = l.to.iter().collect();
        to.sort();
        missing.extend(to.iter().copied().filter(|t| ir.node(t).is_none() && ir.hyperedge(t).is_none()));
        if l.to.is_empty() {
            out.push(
                Refusal::new(
                    A_LOWERING_OF_NOTHING,
                    format!("The lowering '{}' realises '{}' by nothing", l.id, l.from),
                    "at least one node that realises it",
                    "none",
                    "Lower a node into what realises it, or say why nothing does (`leaf`) and write no lowering.",
                )
                .on(l.id.clone()),
            );
        }
        if !missing.is_empty() {
            out.push(
                Refusal::new(
                    A_LOWERING_OF_NOTHING,
                    format!(
                        "The lowering '{}' names {}, which the IR of '{}' does not hold",
                        l.id,
                        missing.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", "),
                        ir.deployment
                    ),
                    "a lowering between nodes the IR holds",
                    format!("{} id(s) of nothing", missing.len()),
                    "Lower only between nodes of the IR; rebuild it from the spec.",
                )
                .on(l.id.clone()),
            );
            continue;
        }
        let Some(r) = from.and_then(|f| f.level.rank()) else {
            continue;
        };
        let Some(t) = l.to.iter().filter_map(|id| ir.node(id)?.level.rank()).min() else {
            continue;
        };
        let between: BTreeSet<Level> = Level::ALL.into_iter().filter(|lv| lv.rank().is_some_and(|x| x > r && x < t)).collect();
        let skipped: BTreeSet<Level> = l.skipped.iter().copied().collect();
        if skipped != between {
            let words = |s: &BTreeSet<Level>| if s.is_empty() { "none".to_string() } else { s.iter().map(|l| l.word()).collect::<Vec<_>>().join(", ") };
            out.push(
                Refusal::new(
                    A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN,
                    format!("The lowering '{}' says it skips {}", l.id, words(&skipped)),
                    format!("the levels strictly between its source and its nearest target: {}", words(&between)),
                    words(&skipped),
                    "Record as skipped exactly the levels the lowering passes over, each as empty.",
                )
                .on(l.id.clone()),
            );
        }
    }
    out
}

/// Every node at L0–L5 realised by some lowering, or saying why nothing
/// realises it ([`LEAF_ATTR`]): the relation is total down to L6.
pub fn totality(ir: &Ir) -> Vec<Refusal> {
    let realised: BTreeSet<&str> = ir.lowerings.iter().map(|l| l.from.as_str()).collect();
    let mut nodes: Vec<_> = ir.nodes.iter().filter(|n| n.level.rank().is_some_and(|r| r < 6)).collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    nodes
        .into_iter()
        .filter(|n| !realised.contains(n.id.as_str()) && n.attrs.get(LEAF_ATTR).and_then(Value::as_str).is_none_or(|w| w.trim().is_empty()))
        .map(|n| {
            Refusal::new(
                A_NODE_NOTHING_REALISES,
                format!("Nothing realises '{}' at {}, and it says no reason why", n.id, n.level.word()),
                "a lowering into the levels below it, or a `leaf` reason saying why none is",
                "neither",
                "Lower the node into what realises it, or record why nothing does.",
            )
            .on(n.id.clone())
        })
        .collect()
}

/// Every hyperedge pinning at least one node.
pub fn pins(ir: &Ir) -> Vec<Refusal> {
    let mut edges: Vec<_> = ir.hyperedges.iter().filter(|h| h.pinned().is_empty()).collect();
    edges.sort_by(|a, b| a.id.cmp(&b.id));
    edges
        .into_iter()
        .map(|h| {
            Refusal::new(
                A_HYPEREDGE_THAT_PINS_NOTHING,
                format!("The {} hyperedge '{}' pins no node", h.kind.word(), h.id),
                "a hyperedge joining the nodes it is between, by id",
                "no pin names a node",
                "Pin the edge to the nodes it joins.",
            )
            .on(h.id.clone())
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Choices.

/// Every choice node with at least one legal alternative.
pub fn choices(ir: &Ir) -> Vec<Refusal> {
    let mut out = Vec::new();
    let mut cs: Vec<_> = ir.choices.iter().collect();
    cs.sort_by(|a, b| a.id.cmp(&b.id));
    for c in cs {
        if c.alternatives.iter().any(|a| a.legal) {
            continue;
        }
        let why: Vec<String> =
            c.alternatives.iter().map(|a| format!("'{}' ({})", a.value, a.why.as_deref().unwrap_or("not legal"))).collect();
        let at = c.decided.clone().unwrap_or_else(|| c.at.clone());
        out.push(
            Refusal::new(
                A_CHOICE_WITH_NO_LEGAL_ALTERNATIVE,
                format!("The choice at '{}' has no alternative that could be built", c.at),
                "at least one alternative that names something that exists and checks",
                if why.is_empty() { "none was written".to_string() } else { why.join("; ") },
                format!("Under `{at}`, name a value that exists and checks, or choose one that does."),
            )
            .on(at),
        );
    }
    out
}

// ---------------------------------------------------------------------------
// V16: the lift.

/// The rows the IR holds (`path → value`, from every node's and hyperedge's
/// [`SPEC_ATTR`]), and a refusal for each path two holders give different
/// values.
pub fn lift(ir: &Ir) -> (BTreeMap<String, Value>, Vec<Refusal>) {
    let mut rows: BTreeMap<String, (Value, String)> = BTreeMap::new();
    let mut clash: BTreeMap<String, (String, String)> = BTreeMap::new();
    let holders = ir.nodes.iter().map(|n| (&n.id, &n.attrs)).chain(ir.hyperedges.iter().map(|h| (&h.id, &h.attrs)));
    for (id, attrs) in holders {
        let Some(Value::Object(held)) = attrs.get(SPEC_ATTR) else {
            continue;
        };
        for (path, value) in held {
            match rows.get(path) {
                Some((v, by)) if v != value => {
                    clash.entry(path.clone()).or_insert_with(|| (by.clone(), id.clone()));
                }
                Some(_) => {}
                None => {
                    rows.insert(path.clone(), (value.clone(), id.clone()));
                }
            }
        }
    }
    let refusals = clash
        .into_iter()
        .map(|(path, (a, b))| {
            Refusal::new(
                A_LIFT_THAT_IS_NOT_THE_SPEC,
                format!("'{a}' and '{b}' hold different values for `{path}`"),
                "one value for each path of the spec, whichever node holds it",
                "two",
                "Rebuild the IR from the spec; a change to the IR must be a change to the spec.",
            )
            .on(path)
        })
        .collect();
    (rows.into_iter().map(|(k, (v, _))| (k, v)).collect(), refusals)
}

/// The digest of a set of rows, as the builder notes it.
fn rows_digest(rows: &BTreeMap<String, Value>) -> String {
    let m: Map<String, Value> = rows.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    pact_loader::serving::resolved::json::digest_of(&Value::Object(m))
}

fn lift_refusals(ir: &Ir) -> Vec<Refusal> {
    let (rows, mut out) = lift(ir);
    if let Some(noted) = noted_lift(ir) {
        let now = rows_digest(&rows);
        if now != noted {
            out.push(
                Refusal::new(
                    A_LIFT_THAT_IS_NOT_THE_SPEC,
                    format!("The IR of '{}' lifts back to {now}, and the spec it was built from to {noted}", ir.deployment),
                    "an IR whose L2-L4 lift back to the spec it was built from",
                    format!("{} row(s) that lift to another spec", rows.len()),
                    "Rebuild the IR from the spec; a change to the IR must be a change to the spec (an IR-only rewrite is refused).",
                )
                .on(ir.deployment.clone()),
            );
        }
    }
    out
}

/// V16 against the resolved deployment itself: every written row of its
/// fields table held by the IR at its value, and nothing else held. One
/// refusal per path that differs, sorted by path.
pub fn lifts_back(ir: &Ir, rd: &ResolvedDeployment) -> Vec<Refusal> {
    let (rows, mut out) = lift(ir);
    let spec: BTreeMap<String, Value> =
        rd.fields.iter().filter(|f| f.origin != "absent-means").map(|f| (f.path.clone(), f.value.clone())).collect();
    let paths: BTreeSet<&String> = rows.keys().chain(spec.keys()).collect();
    for path in paths {
        let (a, b) = (rows.get(path), spec.get(path));
        if a == b {
            continue;
        }
        let shown = |v: Option<&Value>| v.map_or_else(|| "nothing".to_string(), Value::to_string);
        out.push(
            Refusal::new(
                A_LIFT_THAT_IS_NOT_THE_SPEC,
                format!("The IR of '{}' lifts `{path}` back to {}", ir.deployment, shown(a)),
                format!("{}, as the spec writes it", shown(b)),
                shown(a),
                "Rebuild the IR from the spec; a change to the IR must be a change to the spec.",
            )
            .on(path.clone()),
        );
    }
    out
}

// ---------------------------------------------------------------------------
// V17, V18, V19.

/// The schema's cadences, coarse to fine.
fn cadence_order() -> &'static [String] {
    use std::sync::OnceLock;
    static ORDER: OnceLock<Vec<String>> = OnceLock::new();
    ORDER.get_or_init(|| {
        let mut d = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(pact_loader::serving::lock::SPEC_SCHEMA, &mut d);
        pact_loader::serving::cadence_order(&schema)
    })
}

/// The pools every node an edge pins belongs to.
fn edge_pools(ir: &Ir, h: &Hyperedge) -> BTreeSet<String> {
    h.pinned().into_iter().flat_map(|id| pools_of(ir, id)).collect()
}

/// V17: no control or dataflow hyperedge joins two pools at a cadence that
/// stays inside one unit.
pub fn v17(ir: &Ir) -> Vec<Refusal> {
    let order = cadence_order();
    let mut out = Vec::new();
    for h in ir.hyperedges.iter().filter(|h| matches!(h.kind, EdgeKind::Control | EdgeKind::Dataflow)) {
        let cadence = h.cadence.clone().unwrap_or_else(|| "request".to_string());
        if pact_loader::serving::edges::crosses_pools(order, &cadence) != Some(false) {
            continue;
        }
        let pools = edge_pools(ir, h);
        if pools.len() < 2 {
            continue;
        }
        out.push(
            Refusal::new(
                A_ROUTE_EDGE_FINER_THAN_REQUEST_ACROSS_POOLS,
                format!(
                    "The {} hyperedge '{}' joins {} every {cadence}",
                    h.kind.word(),
                    h.id,
                    pools.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(" and ")
                ),
                "an edge between pools no finer than a request (a streamed chunk at the finest)",
                format!("'{cadence}', which happens inside one unit"),
                "Put both ends on one pool, or make the hand-off at a request (or chunk) boundary.",
            )
            .on(h.id.clone()),
        );
    }
    out
}

/// V18: every may-edge that needs a completion has one.
pub fn v18(ir: &Ir) -> Vec<Refusal> {
    let mut out = Vec::new();
    for h in ir.hyperedges.iter().filter(|h| h.kind == EdgeKind::Dataflow) {
        let may = h.attrs.get("strength").and_then(Value::as_str) == Some("may");
        let needs = h.attrs.get("needs-completion").and_then(Value::as_bool) != Some(false);
        let has = h.attrs.get("completion").is_some_and(|c| !c.is_null());
        if may && needs && !has {
            out.push(
                Refusal::new(
                    A_MAY_EDGE_WITH_NO_COMPLETION,
                    format!("The edge '{}' may carry state between its ends, and nothing completes it", h.id),
                    "a written hand-off or a record's default that carries it",
                    "none",
                    "Write a hand-off for it, or use an engine whose record says how it is carried.",
                )
                .on(h.id.clone()),
            );
        }
    }
    out
}

/// The port of `node` a dataflow edge of `payload` meets in `direction`:
/// the port of that payload, or — the node having no port of it — its one
/// port in that direction, if it has exactly one (so its payload can be
/// compared). `None` when neither.
fn port<'a>(ir: &'a Ir, node: &str, direction: Direction, payload: &str) -> Option<&'a Port> {
    let n = ir.node(node)?;
    if let Some(p) = n.ports.iter().find(|p| p.direction == direction && p.payload == payload) {
        return Some(p);
    }
    let mut one = n.ports.iter().filter(|p| p.direction == direction);
    match (one.next(), one.next()) {
        (Some(p), None) => Some(p),
        _ => None,
    }
}

/// What a port's attribute is when nothing says (docs/102 §4.4): it decides
/// nothing.
const UNKNOWN: &str = "unknown";

/// V19: on every dataflow hyperedge, each producer's out port and each
/// consumer's in port of its payload meet — the same payload, and no
/// attribute known on both ends with two values (`unknown` decides
/// nothing) — or an enforcer is pinned between. As the resolved deployment
/// holds it (`pact_loader::serving::resolved::ports::compatible`), the
/// fingerprint is not compared: it names the state a port carries (two
/// layouts of one model are two states), and two states whose attributes
/// agree meet through the connector between them.
pub fn v19(ir: &Ir) -> Vec<Refusal> {
    let mut out = Vec::new();
    for h in ir.hyperedges.iter().filter(|h| h.kind == EdgeKind::Dataflow) {
        let Some(payload) = h.attrs.get("payload").and_then(Value::as_str) else {
            continue;
        };
        if let Some(enforcers) = h.pins.get("enforcer").filter(|e| !e.is_empty()) {
            // An enforcer converts between the two ends: a node of the IR
            // with a way in and a way out.
            let bad: Vec<&String> = enforcers
                .iter()
                .filter(|e| {
                    ir.node(e).is_none_or(|n| !n.ports.iter().any(|p| p.direction == Direction::In) || !n.ports.iter().any(|p| p.direction == Direction::Out))
                })
                .collect();
            if !bad.is_empty() {
                out.push(
                    Refusal::new(
                        PORTS_THAT_DO_NOT_MEET,
                        format!("'{}' names {} as what converts its '{payload}' between its ends", h.id, bad.iter().map(|b| format!("'{b}'")).collect::<Vec<_>>().join(", ")),
                        "an enforcer that is a node of the IR with an in port and an out port",
                        "no such node",
                        "Pin as the enforcer the node that converts the payload, by id.",
                    )
                    .on(h.id.clone()),
                );
            }
            continue;
        }
        let producers = h.pins.get("producers").cloned().unwrap_or_default();
        let consumers = h.pins.get("consumers").cloned().unwrap_or_default();
        let mut missing: Vec<String> = Vec::new();
        for (ends, direction) in [(&producers, Direction::Out), (&consumers, Direction::In)] {
            for e in ends.iter().filter(|e| ir.node(e).is_some() && port(ir, e, direction, payload).is_none()) {
                missing.push(format!("'{e}' has no {} port for it", direction.word()));
            }
        }
        if !missing.is_empty() {
            missing.sort();
            out.push(
                Refusal::new(
                    PORTS_THAT_DO_NOT_MEET,
                    format!("'{}' hands '{payload}' between ends that have no port for it", h.id),
                    "each producer an out port and each consumer an in port of what the edge carries",
                    missing.join(", "),
                    "Give each end a port of the payload, or put a node between them that converts it.",
                )
                .on(h.id.clone()),
            );
        }
        for p in &producers {
            for c in &consumers {
                let (Some(a), Some(b)) = (port(ir, p, Direction::Out, payload), port(ir, c, Direction::In, payload)) else {
                    continue;
                };
                fn known(v: Option<&String>) -> Option<&String> {
                    v.filter(|v| v.as_str() != UNKNOWN)
                }
                let differ: Vec<String> = a
                    .attrs
                    .keys()
                    .chain(b.attrs.keys())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .filter(|k| matches!((known(a.attrs.get(*k)), known(b.attrs.get(*k))), (Some(x), Some(y)) if x != y))
                    .map(|k| format!("{k}: {} against {}", a.attrs[k], b.attrs[k]))
                    .collect();
                if a.payload == b.payload && differ.is_empty() {
                    continue;
                }
                out.push(
                    Refusal::new(
                        PORTS_THAT_DO_NOT_MEET,
                        format!("'{p}' hands '{payload}' to '{c}' over '{}', and the two ports do not meet", h.id),
                        "ports equal in payload and attributes, or an enforcer between them",
                        if differ.is_empty() { format!("'{}' against '{}'", a.payload, b.payload) } else { differ.join(", ") },
                        "Make both ends write the payload the same way, or put a node between them that converts it.",
                    )
                    .on(h.id.clone()),
                );
            }
        }
    }
    out
}
