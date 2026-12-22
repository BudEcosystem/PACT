//! The builder's step: L0 references, L1 calls, the prompt-cache edge and a
//! served loop (docs/102 §7.1 rows L0 and L1, §7.3; docs/101 §5.1, §7.4).
//! Owner: slice S2 of phases 5-6.
//!
//! Runs only when the IR is built with a workspace ([`super::WorkspaceInput`]).
//!
//! | What | Becomes |
//! |---|---|
//! | the workspace, each agent, each tool an agent may call, each stage of an agent's loop, each step of a workflow (nested steps included) | an L0 node, op from `spec/serving-ir.yaml` `agent-ops:` (`workspace`, `agent`, `tool`, `loop-stage`, `workflow-step`) |
//! | a step's `then:` outcome, `at-most:`, a stage's `forks: yes` or a step that does `together` / `each`, a `teamwork.waits-for:` | an L0 `control` hyperedge: sequence, loop, fork, join (`then`, `at-most`, `together`, `waits-for`) |
//! | each demand `pact demand` derives (one per agent and model) | an L1 call, `derived`, realised from the agent's L0 node (exact) |
//! | a call whose model row has a `served-by` line naming this deployment | realised by the deployment's L2 route node (exact); otherwise a note and no lowering |
//! | a served call and this deployment's keeps found by a prefix | a `shares-prefix` hyperedge pinning the call, its stable start and the keeps |
//! | a binding's `served-as` naming this deployment | the stage realised by the works the deployment's fork pins, and a choice at the stage; refused when the workspace moved |
//!
//! **An L0 node is a reference, never a copy** (docs/102 §7.1): it carries
//! [`Reference`] `{workspace, path, digest}` and no text of the workspace —
//! no instructions, no `says:`, no description, no tool body. Its attributes
//! are the structure words only (`does`, `forks`, `at-most`, the `then`
//! outcomes, the model and loop an agent names, the tools it may call).
//!
//! **The reference form.** `path` is the dotted path into the loaded
//! document (`agents.solver`, `loops.three-tries.steps.attempt`,
//! `workflows.both.steps.both.steps.solve`, `tools.records`, the empty path
//! for the workspace itself); `digest` is `pact_doc::canonical::digest` of
//! the loaded workspace, what `pact demand` names and a binding records. The
//! loader leaves an agent's `loop: pact:loop/<name>` as that word — a shipped
//! loop's stages are not in the loaded document — so a shipped stage is
//! referenced into the shipped file compiled into `pact` (`spec/loops/`):
//! path `pact:loop/<name>.steps.<stage>`, digest the canonical digest of that
//! file. Node ids are `<workspace>@ws#<path>` (keys percent-encoded as the
//! resolved deployment encodes them; the empty path gives `<workspace>@ws#`)
//! and `<workspace>@ws#call/<agent>/<model>` for a call.
//!
//! What this step relies on from the lower levels (S1's `lower.rs`): the
//! route is the L2 node with the resolved route's id (`<d>#route`; failing
//! that, every L2 node of the deployment), a keep is the L3 node with the
//! resolved keep's id, and a fork is a `control: fork` hyperedge whose pins
//! are all the deployment's nodes. Anything not in the IR is left out and
//! said in a note — this step never makes a node of another level.

use std::collections::{BTreeMap, BTreeSet};

use pact_doc::Node as Doc;
use pact_loader::serving::resolved::ids::{self, encode};
use pact_loader::serving::{Catalogue, text_of, words};
use serde_json::{Value, json};

use super::Inputs;
use crate::Refusal;
use crate::ir::{
    A_REFERENCE_WHOSE_WORKSPACE_MOVED, Alternative, Choice, Control, EdgeKind, Hyperedge, Ir, Level, Lowering, Node, Obligation, Reference, Status,
    agent_ops, ceilings, interfaces_of,
};

/// The namespace every L0 and L1 node is in.
pub(crate) const NAMESPACE: &str = "agent";

/// The origin label of what a model answers (V14): a call's outputs carry it
/// and every lowering of a call maps it to itself.
pub(crate) const MODEL_ORIGIN: &str = "model";

/// The origin label of what a tool answers.
const TOOL_ORIGIN: &str = "tool";

/// The meters a route never bills: no tool call is lowered past L1, so the
/// agent keeps counting them itself (V15 reads `assumes:` for why).
const NOT_BILLED_BY_A_ROUTE: &[&str] = &["tool-calls"];

/// The loops `pact` ships (`spec/loops/`), compiled in: the loader leaves a
/// `pact:loop/<name>` as that word, so their stages are read from here.
const SHIPPED_LOOPS: [(&str, &str); 6] = [
    ("answer-more-than-once", include_str!("../../../../spec/loops/answer-more-than-once.yaml")),
    ("plan-then-do", include_str!("../../../../spec/loops/plan-then-do.yaml")),
    ("react", include_str!("../../../../spec/loops/react.yaml")),
    ("reflexion", include_str!("../../../../spec/loops/reflexion.yaml")),
    ("standard", include_str!("../../../../spec/loops/standard.yaml")),
    ("tree-of-thought", include_str!("../../../../spec/loops/tree-of-thought.yaml")),
];

/// The prefix of an agent's `loop:` naming a shipped loop.
const SHIPPED_PREFIX: &str = "pact:loop/";

// ---------------------------------------------------------------------------
// The step.

pub(crate) fn build(inputs: &Inputs, ir: &mut Ir) {
    let Some(ws) = inputs.workspace.as_ref() else {
        return;
    };
    let ops = AgentOps::read();
    let agents = l0(ir, &ws.name, &ws.digest, ws.node, &ops);
    let d = inputs.deployment.deployment.as_str();
    let route = route_of(ir, &inputs.deployment.route.id, d);
    let keeps: Vec<(String, String)> = inputs
        .deployment
        .keeps
        .iter()
        .filter(|k| k.found_by.as_deref().is_some_and(|f| pact_loader::serving::exposure::FOUND_BY_START.contains(&f)))
        .map(|k| (k.id.clone(), k.kept_apart_by.clone().unwrap_or_else(|| "tenant".to_string())))
        .collect();
    for demand in &ws.demands {
        let Some(agent) = demand.agent.as_deref().and_then(|a| agents.iter().find(|x| x.name == a)) else {
            continue;
        };
        let call = CallFacts {
            id: call_id(&ws.name, &agent.name, &demand.model),
            agent: agent.clone(),
            model: demand.model.clone(),
            served_by: served_by(&inputs.catalogue, &demand.model),
            demand: demand.to_json(),
            reuse_known: demand.reuse.is_some(),
            media: media(demand),
        };
        add_call(ir, &call, &ops);
        lower_call(ir, d, &route, &call);
        if call.served_by.contains(d) {
            shares_prefix(ir, d, &call, &keeps);
        }
    }
    for served in served_as(&inputs.catalogue, &ws.name, d) {
        let rewrite = served.rewrite.as_deref().and_then(|r| RewriteTerms::read(&inputs.catalogue, r));
        let vouched = vouched(inputs, &served, rewrite.as_ref());
        serve_loop(ir, d, &ws.name, &ws.digest, &served, rewrite.as_ref(), vouched);
    }
    // Every L0 and L1 node nothing of this deployment realises says why
    // (docs/102 §7.3: nothing is left silent).
    let realised: BTreeSet<String> = ir.lowerings.iter().map(|l| l.from.clone()).collect();
    for n in ir.nodes.iter_mut().filter(|n| matches!(n.level, Level::L0 | Level::L1) && !realised.contains(&n.id)) {
        let why = match n.level {
            Level::L1 => "no `served-by` line names this deployment for the call's model, so no level of it realises the call",
            _ => "the agent's own runtime runs it; nothing of this deployment realises it",
        };
        n.attrs.entry(super::lower::LEAF_ATTR.to_string()).or_insert_with(|| json!(why));
    }
}

/// Whether the served form of `served` is vouched for: a passing verdict of
/// the catalogue under the key the gate files a run of the deployment's
/// revision with the binding's `served-as` in its bound set (doc 101 §7.4:
/// lowered only when the evals pass on the lowered form), at the gate the
/// rewrite's obligation asks (approximate: the full suite, dark). `Err`
/// says why not.
fn vouched(inputs: &Inputs, served: &ServedAs, rewrite: Option<&RewriteTerms>) -> Result<(), String> {
    let Some(lock) = inputs.lock else {
        return Err("the deployment is not locked to a revision, so no verdict can vouch for its served form".to_string());
    };
    let cat = &inputs.catalogue;
    let rd = inputs.deployment;
    let revision = pact_control::gate::key::revision(&rd.revision.spec, &lock.digest);
    let bound: Vec<pact_loader::serving::bindings::BindingRecord> =
        pact_control::gate::bound::bound(cat, &rd.deployment).into_iter().map(|b| b.record).collect();
    let in_play: Vec<&pact_loader::serving::bindings::BindingRecord> = bound.iter().collect();
    if !in_play.iter().any(|b| b.binds.iter().any(|a| a.agent == served.agent && a.served_as.is_some())) {
        return Err(format!("bindings/{}.yaml is not in the bound set of '{}'", served.binding, rd.deployment));
    }
    let key = pact_control::gate::key::compute(cat, &revision, &in_play);
    let (need, dark) = match rewrite.map_or(Obligation::Approximate, |r| r.obligation) {
        Obligation::Approximate => ("full", true),
        Obligation::RefinesWithin(_) => ("smoke", false),
        Obligation::Exact => ("none", false),
    };
    let weight = |g: &str| match g.trim() {
        "full" => 2,
        "smoke" => 1,
        _ => 0,
    };
    let passed = pact_loader::serving::bindings::verdicts(cat).iter().any(|v| {
        v.digest == key.digest
            && weight(&v.gate) >= weight(need)
            && (!dark || v.dark)
            && !v.results.is_empty()
            && v.results.values().all(|r| r.passed)
    });
    if passed {
        Ok(())
    } else {
        Err(format!(
            "no passing verdict is filed under {} — the revision with '{}' served — at the {need} gate{}",
            key.digest,
            served.stage,
            if dark { ", dark" } else { "" }
        ))
    }
}

// ---------------------------------------------------------------------------
// The agent-ops table.

/// `spec/serving-ir.yaml` `agent-ops:`, read once per build.
#[derive(Debug, Clone, Default)]
pub(crate) struct AgentOps {
    ops: BTreeMap<String, String>,
    edges: BTreeMap<String, (EdgeKind, Option<Control>)>,
}

impl AgentOps {
    pub(crate) fn read() -> AgentOps {
        let mut out = AgentOps::default();
        for row in agent_ops() {
            if let Some(op) = row.op {
                out.ops.insert(row.element.clone(), op);
            }
            if let Some(kind) = row.edge {
                out.edges.insert(row.element, (kind, row.control));
            }
        }
        out
    }

    fn op(&self, element: &str) -> Option<&str> {
        self.ops.get(element).map(String::as_str)
    }

    fn edge(&self, element: &str) -> Option<(EdgeKind, Option<Control>)> {
        self.edges.get(element).copied()
    }
}

// ---------------------------------------------------------------------------
// Ids and references.

/// The id of the L0 node at `path` of workspace `ws`.
pub(crate) fn l0_id(ws: &str, path: &str) -> String {
    format!("{}@ws#{}", encode(ws), id_path(path))
}

/// The id of the L1 call of `agent` to `model`.
pub(crate) fn call_id(ws: &str, agent: &str, model: &str) -> String {
    format!("{}@ws#call/{}/{}", encode(ws), encode(agent), encode(model))
}

/// A dotted path with every key percent-encoded, a shipped loop's prefix
/// kept as it is written.
fn id_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(SHIPPED_PREFIX) {
        let (name, tail) = rest.split_once('.').unwrap_or((rest, ""));
        let tail = if tail.is_empty() { String::new() } else { format!(".{}", id_path(tail)) };
        return format!("{SHIPPED_PREFIX}{}{tail}", encode(name));
    }
    path.split('.').filter(|s| !s.is_empty()).map(encode).collect::<Vec<_>>().join(".")
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_string() } else { format!("{path}.{key}") }
}

/// An L0 node: a reference into the workspace and nothing of its text.
fn l0_node(ws: &str, path: &str, digest: &str, op: &str) -> Node {
    let mut n = Node::new(l0_id(ws, path), Level::L0, NAMESPACE, op, Level::L0.status().unwrap_or(Status::Referenced));
    n.interfaces = interfaces_of(op);
    n.provenance.reference = Some(Reference { workspace: ws.to_string(), path: path.to_string(), digest: digest.to_string() });
    n
}

fn l0_edge(ws: &str, id: String, path: &str, digest: &str, (kind, control): (EdgeKind, Option<Control>), pins: Vec<(&str, Vec<String>)>) -> Hyperedge {
    let mut h = Hyperedge::new(id, kind);
    h.control = control;
    h.level = Some(Level::L0);
    for (role, mut ids) in pins {
        ids.sort();
        ids.dedup();
        h.pins.insert(role.to_string(), ids);
    }
    h.provenance.reference = Some(Reference { workspace: ws.to_string(), path: path.to_string(), digest: digest.to_string() });
    h
}

/// A scalar of the document as an attribute: numbers stay numbers.
fn scalar(n: &Doc) -> Option<Value> {
    match &n.value {
        pact_doc::Value::Int(i) => Some(json!(i)),
        pact_doc::Value::Float(f) => Some(json!(f)),
        _ => text_of(n).map(|t| t.parse::<u64>().map_or_else(|_| json!(t), |u| json!(u))),
    }
}

/// A map of the document, its keys sorted.
fn sorted(map: Option<&Doc>) -> Vec<(&str, &Doc)> {
    let mut v: Vec<(&str, &Doc)> = map.and_then(Doc::as_map).into_iter().flatten().map(|(k, e)| (k.as_str(), &e.node)).collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

fn says_yes(n: Option<&Doc>) -> bool {
    n.and_then(text_of).is_some_and(|t| matches!(t.as_str(), "yes" | "true" | "on"))
}

/// The digest a shipped loop's stages are referenced at, and the loop read.
fn shipped(name: &str) -> Option<(Doc, String)> {
    let (_, text) = SHIPPED_LOOPS.iter().find(|(n, _)| *n == name)?;
    let doc = pact_doc::parse_yaml(text, camino::Utf8Path::new(&format!("spec/loops/{name}.yaml"))).ok()?;
    let digest = pact_doc::canonical::digest(&doc);
    Some((doc, digest))
}

/// The names of the loops `pact` ships, as this step reads them.
#[cfg(test)]
pub(crate) fn shipped_loop_names() -> Vec<&'static str> {
    SHIPPED_LOOPS.iter().map(|(n, _)| *n).collect()
}

// ---------------------------------------------------------------------------
// L0.

/// One agent at L0, with what its call needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentL0 {
    pub(crate) name: String,
    pub(crate) id: String,
    /// The tools it may call, `(name, id)`, sorted.
    pub(crate) tools: Vec<(String, String)>,
    /// What its stable start is referenced as: its instructions, then its
    /// tools' manifests (D3).
    pub(crate) start: Vec<String>,
    /// Ceiling word → meter, for every ceiling its `limits:` writes.
    pub(crate) ceilings: BTreeMap<String, String>,
}

/// The L0 nodes and edges of `doc` (the workspace `ws`, loaded clean, at
/// `digest`). Returns the agents, sorted by name.
pub(crate) fn l0(ir: &mut Ir, ws: &str, digest: &str, doc: &Doc, ops: &AgentOps) -> Vec<AgentL0> {
    let ceiling_words = ceilings();
    if let Some(op) = ops.op("workspace") {
        ir.nodes.push(l0_node(ws, "", digest, op));
    }
    let tools_written: BTreeSet<&str> = sorted(doc.get("tools")).into_iter().map(|(k, _)| k).collect();
    let agents: Vec<(&str, &Doc)> = sorted(doc.get("agents")).into_iter().filter(|(_, a)| !says_yes(a.get("base"))).collect();
    let mut out = Vec::new();
    let mut tools_used: BTreeSet<String> = BTreeSet::new();
    let mut loops_used: BTreeSet<String> = BTreeSet::new();
    let Some(agent_op) = ops.op("agent") else {
        ir.notes.push("`agent-ops:` has no row for an agent, so no agent of the workspace is in the IR".to_string());
        return out;
    };
    for (name, a) in &agents {
        let path = join("agents", name);
        let mut node = l0_node(ws, &path, digest, agent_op);
        let model = words(a.get("model")).into_iter().next().unwrap_or_else(|| pact_control::demand::derive::UNPINNED.to_string());
        node.attrs.insert("model".into(), json!(model));
        let loop_word = a.get("loop").and_then(text_of);
        if let Some(l) = &loop_word {
            node.attrs.insert("loop".into(), json!(l));
            loops_used.insert(l.clone());
        }
        let mut tools: Vec<String> = words(a.get("uses")).into_iter().filter(|t| tools_written.contains(t.as_str())).collect();
        tools.sort();
        tools.dedup();
        node.attrs.insert("tools".into(), json!(tools));
        let limits: BTreeMap<String, Value> = sorted(a.get("limits"))
            .into_iter()
            .filter(|(k, _)| ceiling_words.contains_key(*k))
            .filter_map(|(k, v)| Some((k.to_string(), scalar(v)?)))
            .collect();
        if !limits.is_empty() {
            node.attrs.insert("ceilings".into(), json!(limits));
        }
        node.origin = vec![MODEL_ORIGIN.to_string()];
        let mut start = vec![if a.get("instructions").is_some() { join(&path, "instructions") } else { path.clone() }];
        start.extend(tools.iter().map(|t| join("tools", t)));
        out.push(AgentL0 {
            name: (*name).to_string(),
            id: node.id.clone(),
            tools: tools.iter().map(|t| (t.clone(), l0_id(ws, &join("tools", t)))).collect(),
            start,
            ceilings: limits.keys().filter_map(|k| Some((k.clone(), ceiling_words.get(k)?.clone()))).collect(),
        });
        tools_used.extend(tools);
        ir.nodes.push(node);
        // An agent's team: started all at once (a fork), waited for (a join).
        let team: Vec<String> = sorted(a.get("team"))
            .into_iter()
            .map(|(k, _)| k)
            .filter(|m| agents.iter().any(|(n, _)| n == m))
            .map(|m| l0_id(ws, &join("agents", m)))
            .collect();
        let teamwork = a.get("teamwork");
        let me = l0_id(ws, &path);
        if !team.is_empty() {
            if teamwork.and_then(|t| t.get("starts")).and_then(text_of).as_deref() == Some("all-at-once")
                && let Some(e) = ops.edge("together")
            {
                ir.hyperedges.push(l0_edge(
                    ws,
                    format!("{me}/together"),
                    &join(&path, "teamwork.starts"),
                    digest,
                    e,
                    vec![("from", vec![me.clone()]), ("branches", team.clone())],
                ));
            }
            if let Some(w) = teamwork.and_then(|t| t.get("waits-for")).and_then(text_of)
                && let Some(e) = ops.edge("waits-for")
            {
                let mut h = l0_edge(
                    ws,
                    format!("{me}/waits-for"),
                    &join(&path, "teamwork.waits-for"),
                    digest,
                    e,
                    vec![("branches", team.clone()), ("to", vec![me.clone()])],
                );
                h.attrs.insert("waits-for".into(), json!(w));
                ir.hyperedges.push(h);
            }
        }
    }
    if let Some(tool_op) = ops.op("tool") {
        for t in &tools_used {
            let mut n = l0_node(ws, &join("tools", t), digest, tool_op);
            n.origin = vec![TOOL_ORIGIN.to_string()];
            ir.nodes.push(n);
        }
    }
    let loops = doc.get("loops");
    for l in &loops_used {
        if let Some(written) = loops.and_then(|m| m.get(l)) {
            let path = join(&join("loops", l), "steps");
            steps(ir, ws, digest, &path, written.get("steps"), ops, "loop-stage");
        } else if let Some(name) = l.strip_prefix(SHIPPED_PREFIX) {
            match shipped(name) {
                Some((doc, shipped_digest)) => {
                    let path = format!("{SHIPPED_PREFIX}{name}.steps");
                    steps(ir, ws, &shipped_digest, &path, doc.get("steps"), ops, "loop-stage");
                }
                None => ir.notes.push(format!("the loop '{l}' is not one `pact` ships, so its stages are not in the IR")),
            }
        } else {
            ir.notes.push(format!("the loop '{l}' is not written in the workspace, so its stages are not in the IR"));
        }
    }
    for (w, flow) in sorted(doc.get("workflows")) {
        let path = join(&join("workflows", w), "steps");
        steps(ir, ws, digest, &path, flow.get("steps"), ops, "workflow-step");
    }
    out
}

/// The stages or steps of one `steps:` map at `path` (`….steps`), nested
/// steps included, and the control edges between them.
fn steps(ir: &mut Ir, ws: &str, digest: &str, path: &str, map: Option<&Doc>, ops: &AgentOps, element: &str) -> Vec<String> {
    let Some(op) = ops.op(element) else {
        ir.notes.push(format!("`agent-ops:` has no row for a {element}, so none is in the IR"));
        return Vec::new();
    };
    let entries = sorted(map);
    let names: BTreeSet<&str> = entries.iter().map(|(k, _)| *k).collect();
    let mut ids = Vec::new();
    for (name, step) in &entries {
        let at = join(path, name);
        let mut node = l0_node(ws, &at, digest, op);
        let id = node.id.clone();
        let does = step.get("does").and_then(text_of);
        if let Some(d) = &does {
            node.kind = Some(d.clone());
            node.attrs.insert("does".into(), json!(d));
        }
        let forks = says_yes(step.get("forks"));
        if forks {
            node.attrs.insert("forks".into(), json!("yes"));
        }
        let at_most = step.get("at-most").and_then(scalar);
        if let Some(n) = &at_most {
            node.attrs.insert("at-most".into(), n.clone());
        }
        let then = sorted(step.get("then"));
        if !then.is_empty() {
            node.attrs.insert("then".into(), json!(then.iter().map(|(k, _)| *k).collect::<Vec<_>>()));
        }
        ir.nodes.push(node);
        ids.push(id.clone());
        // Nested steps (`each`, `together`, `repeat`).
        let children = if step.get("steps").is_some() {
            steps(ir, ws, digest, &join(&at, "steps"), step.get("steps"), ops, element)
        } else {
            Vec::new()
        };
        if let Some(e) = ops.edge("then") {
            for (outcome, target) in &then {
                let Some(target) = text_of(target).filter(|t| names.contains(t.as_str())) else {
                    continue;
                };
                let mut h = l0_edge(
                    ws,
                    format!("{id}/then/{}", encode(outcome)),
                    &join(&join(&at, "then"), outcome),
                    digest,
                    e,
                    vec![("from", vec![id.clone()]), ("to", vec![l0_id(ws, &join(path, &target))])],
                );
                h.attrs.insert("on".into(), json!(outcome));
                ir.hyperedges.push(h);
            }
        }
        if let (Some(n), Some(e)) = (&at_most, ops.edge("at-most")) {
            let mut h = l0_edge(ws, format!("{id}/at-most"), &join(&at, "at-most"), digest, e, vec![("body", vec![id.clone()])]);
            h.attrs.insert("at-most".into(), n.clone());
            ir.hyperedges.push(h);
        }
        let together = matches!(does.as_deref(), Some("together" | "each")) && !children.is_empty();
        if (forks || together)
            && let Some(e) = ops.edge("together")
        {
            let branches = if together { children.clone() } else { vec![id.clone()] };
            let mut h = l0_edge(
                ws,
                format!("{id}/together"),
                &join(&at, if together { "steps" } else { "forks" }),
                digest,
                e,
                vec![("from", vec![id.clone()]), ("branches", branches)],
            );
            if forks && let Some(n) = &at_most {
                h.attrs.insert("width".into(), n.clone());
            }
            ir.hyperedges.push(h);
        }
        if let Some(w) = step.get("teamwork").and_then(|t| t.get("waits-for")).and_then(text_of)
            && !children.is_empty()
            && let Some(e) = ops.edge("waits-for")
        {
            let mut h = l0_edge(
                ws,
                format!("{id}/waits-for"),
                &join(&at, "teamwork.waits-for"),
                digest,
                e,
                vec![("branches", children.clone()), ("to", vec![id.clone()])],
            );
            h.attrs.insert("waits-for".into(), json!(w));
            ir.hyperedges.push(h);
        }
    }
    ids
}

// ---------------------------------------------------------------------------
// L1.

/// What one L1 call is made from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CallFacts {
    pub(crate) id: String,
    pub(crate) agent: AgentL0,
    pub(crate) model: String,
    /// The deployments the model's catalogue row is served by, sorted.
    pub(crate) served_by: BTreeSet<String>,
    /// The demand, as `pact demand --json` prints it.
    pub(crate) demand: Value,
    /// Whether every step of the trace said how much of it repeats.
    pub(crate) reuse_known: bool,
    pub(crate) media: Vec<String>,
}

/// The deployments the catalogue's row of `model` names under `served-by`.
fn served_by(cat: &Catalogue, model: &str) -> BTreeSet<String> {
    cat.model(model).map(pact_loader::serving::bindings::deployments_of).unwrap_or_default()
}

/// What a demand's requests carry, by quantity, sorted.
fn media(d: &pact_control::demand::Demand) -> Vec<String> {
    let mut out = BTreeSet::new();
    for r in &d.requests {
        out.insert("text-tokens".to_string());
        if r.images.is_some() {
            out.insert("images".to_string());
        }
        if r.audio_seconds.is_some() {
            out.insert("audio-seconds".to_string());
        }
    }
    out.into_iter().collect()
}

/// The L1 node of `call` and its lowering from the agent (exact).
pub(crate) fn add_call(ir: &mut Ir, call: &CallFacts, ops: &AgentOps) {
    let Some(op) = ops.op("call") else {
        return;
    };
    let mut n = Node::new(call.id.clone(), Level::L1, NAMESPACE, op, Level::L1.status().unwrap_or(Status::Derived));
    n.interfaces = interfaces_of(op);
    n.origin = vec![MODEL_ORIGIN.to_string()];
    n.attrs.insert("agent".into(), json!(call.agent.name));
    n.attrs.insert("model".into(), json!(call.model));
    for key in ["requests", "turns", "reuse", "rounds", "requirements", "promises", "implied", "totals"] {
        if let Some(v) = call.demand.get(key) {
            n.attrs.insert(key.to_string(), v.clone());
        }
    }
    n.attrs.insert("tools".into(), json!(call.agent.tools.iter().map(|(t, _)| t).collect::<Vec<_>>()));
    n.attrs.insert("media".into(), json!(call.media));
    n.attrs.insert("served-by".into(), json!(call.served_by));
    ir.nodes.push(n);
    let mut l = Lowering::new(format!("{}=>{}", call.agent.id, call.id), call.agent.id.clone(), vec![call.id.clone()], Obligation::Exact);
    l.meters = call.agent.ceilings.clone();
    l.origin.insert(MODEL_ORIGIN.to_string(), MODEL_ORIGIN.to_string());
    l.assumes.push(format!("the demand of '{}' on '{}', as `pact demand` derives it", call.agent.name, call.model));
    ir.lowerings.push(l);
}

/// What realises a call at L2: the route node, or failing that every L2
/// node of the deployment, sorted.
pub(crate) fn route_of(ir: &Ir, route_id: &str, deployment: &str) -> Vec<String> {
    if ir.node(route_id).is_some() {
        return vec![route_id.to_string()];
    }
    let own = format!("{}#", encode(deployment));
    ir.at_level(Level::L2).into_iter().filter(|n| n.id.starts_with(&own)).map(|n| n.id.clone()).collect()
}

/// The lowering of `call` onto this deployment's route, when the model's row
/// says this deployment serves it; otherwise a note.
pub(crate) fn lower_call(ir: &mut Ir, deployment: &str, route: &[String], call: &CallFacts) {
    if !call.served_by.contains(deployment) {
        let by = if call.served_by.is_empty() { "none".to_string() } else { call.served_by.iter().cloned().collect::<Vec<_>>().join(", ") };
        ir.notes.push(format!(
            "a call this deployment does not serve: '{}' asks '{}', which no `served-by` line names '{deployment}' for (served by: {by}), so the call is not lowered here",
            call.agent.name, call.model
        ));
        return;
    }
    if route.is_empty() {
        ir.notes.push(format!(
            "'{deployment}' serves the call of '{}' to '{}', and no L2 node of it is in the IR to realise the call",
            call.agent.name, call.model
        ));
        return;
    }
    let mut l = Lowering::new(format!("{}=>{}", call.id, encode(deployment)), call.id.clone(), route.to_vec(), Obligation::Exact);
    for (word, meter) in &call.agent.ceilings {
        if NOT_BILLED_BY_A_ROUTE.contains(&meter.as_str()) {
            l.assumes.push(format!("`{word}` is counted by the agent: no {meter} is lowered past L1"));
            l.agent_counts.push(word.clone());
        } else {
            l.meters.insert(word.clone(), meter.clone());
        }
    }
    l.origin.insert(MODEL_ORIGIN.to_string(), MODEL_ORIGIN.to_string());
    l.assumes.push(format!("models.{}.served-by names '{deployment}'", call.model));
    ir.lowerings.push(l);
}

// ---------------------------------------------------------------------------
// The prompt-cache edge.

/// The `shares-prefix` hyperedge of a served call: its stable start (the
/// agent's instructions and tool manifests, referenced, D3) and every keep
/// of `keeps` (`(id, kept-apart-by)`) found by a prefix that is in the IR.
pub(crate) fn shares_prefix(ir: &mut Ir, deployment: &str, call: &CallFacts, keeps: &[(String, String)]) {
    let present: Vec<&(String, String)> = keeps.iter().filter(|(id, _)| ir.node(id).is_some()).collect();
    if present.is_empty() {
        ir.notes.push(format!(
            "no keep of '{deployment}' found by a prefix is in the IR, so the stable start of '{}' is joined to nothing",
            call.agent.name
        ));
        return;
    }
    let mut h = Hyperedge::new(format!("{}/shares-prefix", call.id), EdgeKind::SharesPrefix);
    let mut start = vec![call.agent.id.clone()];
    start.extend(call.agent.tools.iter().map(|(_, id)| id.clone()));
    start.sort();
    h.pins.insert("call".into(), vec![call.id.clone()]);
    h.pins.insert("start".into(), start);
    h.pins.insert("keeps".into(), present.iter().map(|(id, _)| id.clone()).collect());
    let mut refs = call.agent.start.clone();
    refs.sort();
    h.attrs.insert("stable-start".into(), json!(refs));
    let (stability, why) = if call.reuse_known {
        ("stable", "every step of the trace said how much of it repeats the one before")
    } else {
        ("unknown", "not every step of the trace said `prefix-tokens`, and reuse is never estimated")
    };
    h.attrs.insert("stability".into(), json!(stability));
    h.attrs.insert("why".into(), json!(why));
    if let Some(r) = call.demand.get("reuse").filter(|r| !r.is_null()) {
        h.attrs.insert("reuse".into(), r.clone());
    }
    let salt: BTreeMap<&str, &str> = present
        .iter()
        .map(|(id, salt)| (id.rsplit('/').next().unwrap_or(id), salt.as_str()))
        .collect();
    h.attrs.insert("salt".into(), json!(salt));
    ir.hyperedges.push(h);
}

// ---------------------------------------------------------------------------
// A served loop.

/// One `served-as` of a binding, naming this deployment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServedAs {
    /// The binding's file name.
    pub(crate) binding: String,
    pub(crate) agent: String,
    /// `loops.<loop>.steps.<stage>`.
    pub(crate) stage: String,
    pub(crate) workspace_digest: String,
    pub(crate) rewrite: Option<String>,
}

/// Every `served-as` of a binding of `workspace` naming `deployment`, by
/// binding then agent.
fn served_as(cat: &Catalogue, workspace: &str, deployment: &str) -> Vec<ServedAs> {
    let mut out = Vec::new();
    for (name, b) in cat.bindings().into_iter().flatten().map(|(k, e)| (k.as_str(), &e.node)) {
        if b.get("workspace").and_then(text_of).as_deref() != Some(workspace) {
            continue;
        }
        for bound in b.get("binds").and_then(Doc::as_list).unwrap_or_default() {
            let Some(s) = bound.get("served-as") else {
                continue;
            };
            if s.get("deployment").and_then(text_of).as_deref() != Some(deployment) {
                continue;
            }
            let (Some(agent), Some(stage), Some(digest)) =
                (bound.get("agent").and_then(text_of), s.get("loop").and_then(text_of), s.get("workspace-digest").and_then(text_of))
            else {
                continue;
            };
            out.push(ServedAs { binding: name.to_string(), agent, stage, workspace_digest: digest, rewrite: s.get("rewrite").and_then(text_of) });
        }
    }
    out.sort_by(|a, b| (&a.binding, &a.agent, &a.stage).cmp(&(&b.binding, &b.agent, &b.stage)));
    out
}

/// What a rewrite record says its served form keeps.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RewriteTerms {
    pub(crate) name: String,
    pub(crate) obligation: Obligation,
    pub(crate) meters: BTreeMap<String, String>,
    pub(crate) origin: BTreeMap<String, String>,
}

impl RewriteTerms {
    /// `rewrites/<name>.yaml`'s obligation (absent means `approximate`),
    /// meters and origin labels.
    fn read(cat: &Catalogue, name: &str) -> Option<RewriteTerms> {
        let r = cat.root.get("rewrites")?.get(name)?;
        Some(RewriteTerms::of(name, r))
    }

    pub(crate) fn of(name: &str, r: &Doc) -> RewriteTerms {
        let within = r.get("within").and_then(text_of).and_then(|t| t.parse::<f64>().ok());
        let obligation = r.get("obligation").and_then(text_of).and_then(|w| Obligation::from_word(&w, within)).unwrap_or(Obligation::Approximate);
        let map = |key: &str| -> BTreeMap<String, String> {
            sorted(r.get(key)).into_iter().filter_map(|(k, v)| Some((k.to_string(), text_of(v)?))).collect()
        };
        RewriteTerms { name: name.to_string(), obligation, meters: map("meters"), origin: map("origin") }
    }
}

/// The two values of the choice at a served stage.
const RUNS_ITS_LOOP: &str = "the agent runs the loop";

/// The stage `served.stage` realised by the works `deployment`'s fork pins
/// and its answering work, and the choice at it; refused, and not lowered,
/// when the workspace moved since its owner agreed
/// (`ir/a-reference-whose-workspace-moved`), when the stage does not fork
/// (`forks: yes`) or may call a tool ([`crate::pushdown::served_stage`]):
/// then the agent runs the loop (the choice is 0). The served alternative
/// is chosen only when `vouched` (a passing verdict under the key with the
/// served form in its bound set); otherwise it stays an alternative, not
/// chosen, saying why.
pub(crate) fn serve_loop(
    ir: &mut Ir,
    deployment: &str,
    ws: &str,
    digest: &str,
    served: &ServedAs,
    rewrite: Option<&RewriteTerms>,
    vouched: Result<(), String>,
) {
    let stage = l0_id(ws, &served.stage);
    let file = format!("bindings/{}.yaml", served.binding);
    let served_value = format!("served by {deployment}");
    let choice = |chosen: usize, lowering: Option<String>, why: Option<String>| Choice {
        id: format!("{stage}/served-as"),
        level: Level::L0,
        at: stage.clone(),
        decided: Some(format!("{file}: {}.served-as", served.agent)),
        alternatives: vec![
            Alternative { index: 0, value: RUNS_ITS_LOOP.to_string(), lowering: None, legal: true, why: None },
            Alternative { index: 1, value: served_value.clone(), lowering: lowering.clone(), legal: lowering.is_some(), why },
        ],
        chosen: Some(chosen),
    };
    if served.workspace_digest != digest {
        ir.refusals.push(
            Refusal::new(
                A_REFERENCE_WHOSE_WORKSPACE_MOVED,
                format!(
                    "'{}' agreed to have '{}' served by '{deployment}' against the workspace '{ws}' at {}, and the workspace is now {digest}",
                    served.agent, served.stage, served.workspace_digest
                ),
                format!("the workspace at {}, as its owner agreed", served.workspace_digest),
                format!("the workspace is now at {digest}"),
                "Propose the pushdown again against the workspace as it is now; until its owner merges it, the agent runs its own loop.",
            )
            .on(format!("binds.{}.served-as.workspace-digest", served.agent))
            .at(file.clone()),
        );
        if ir.node(&stage).is_some() {
            ir.choices.push(choice(0, None, Some(format!("the workspace moved from {} to {digest}", served.workspace_digest))));
        }
        return;
    }
    let Some(node) = ir.node(&stage) else {
        ir.notes.push(format!("{file} serves '{}', which is no stage of the workspace '{ws}', so nothing is lowered", served.stage));
        return;
    };
    // Only a stage whose attempts are independent (`forks: yes`) and that
    // calls no tool can be one forked request of a deployment.
    let forks = node.attrs.get("forks").and_then(Value::as_str) == Some("yes");
    let then: Vec<String> = node.attrs.get("then").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let refused = crate::pushdown::served_stage(&served.agent, &served.stage, forks, &then);
    if !refused.is_empty() {
        let why = refused.iter().map(|r| r.fact.clone()).collect::<Vec<_>>().join("; ");
        ir.refusals.extend(refused.into_iter().map(|r| r.at(file.clone())));
        ir.choices.push(choice(0, None, Some(why)));
        return;
    }
    let own = format!("{}#", encode(deployment));
    let forks: Vec<&Hyperedge> = ir
        .hyperedges
        .iter()
        .filter(|h| h.kind == EdgeKind::Control && h.control == Some(Control::Fork))
        .filter(|h| !h.pins.is_empty() && h.pinned().iter().all(|p| p.starts_with(&own)))
        .collect();
    let mut works: Vec<String> = forks.iter().flat_map(|h| h.pinned()).filter(|p| ir.node(p).is_some()).map(str::to_string).collect();
    if works.is_empty() {
        ir.notes.push(format!("{file} serves '{}' on '{deployment}', which has no fork in the IR to serve it, so nothing is lowered", served.stage));
        return;
    }
    // The work the served form answers from (`route.answers-from`) realises
    // the stage too: its outputs are the stage's answer (V14 holds it).
    let answering = ir
        .node(&ids::route(deployment))
        .and_then(|n| n.attrs.get("answers-from"))
        .and_then(Value::as_str)
        .map(|w| ids::work(deployment, w))
        .filter(|a| ir.node(a).is_some());
    works.extend(answering.clone());
    works.sort();
    works.dedup();
    let mut fork_ids: Vec<&str> = forks.iter().map(|h| h.id.as_str()).collect();
    fork_ids.sort();
    let top = works.iter().filter_map(|w| ir.node(w)?.level.rank()).min().unwrap_or(0);
    let id = format!("{stage}=>{}", encode(deployment));
    let mut l = Lowering::new(id.clone(), stage.clone(), works, rewrite.map_or(Obligation::Approximate, |r| r.obligation));
    l.skipped = Level::ALL.into_iter().filter(|lv| lv.rank().is_some_and(|r| r > 0 && r < top)).collect();
    l.answered_by = answering.iter().cloned().collect();
    l.assumes.push(format!("{file} serves '{}' of '{}' on '{deployment}'", served.stage, served.agent));
    l.assumes.push(format!("forked by {}", fork_ids.join(", ")));
    match rewrite {
        Some(r) => {
            l.meters = r.meters.clone();
            l.origin = r.origin.clone();
            l.assumes.push(format!("the obligation, meters and origin labels of rewrites/{}.yaml", r.name));
        }
        None => l.assumes.push("no rewrite is named, so the served form is approximate and carries no meter or label of its own".to_string()),
    }
    // V14: the stage's outputs are the agent's model's answer, as the agent
    // node's are, and V14 holds them on the answering work alone
    // (`answered_by`). That work carries the labels its own pool gives it
    // (a work on a pool that loads a model carries `model`) and the values
    // the rewrite's `origin:` maps them to. With no rewrite named, an
    // answering work on an operator pool (a vote: no model) carries no
    // label, and V14 refuses the lowering; one on a model's pool carries
    // `model` and the lowering keeps its label.
    if let Some(n) = ir.nodes.iter_mut().find(|n| n.id == stage) {
        n.origin = vec![MODEL_ORIGIN.to_string()];
    }
    if let Some(r) = rewrite.filter(|r| !r.origin.is_empty())
        && let Some(n) = answering.and_then(|a| ir.nodes.iter_mut().find(|n| n.id == a))
    {
        let mut labels: BTreeSet<String> = n.origin.iter().cloned().collect();
        labels.extend(r.origin.values().cloned());
        n.origin = labels.into_iter().collect();
    }
    ir.lowerings.push(l);
    match vouched {
        Ok(()) => ir.choices.push(choice(1, Some(id), None)),
        Err(why) => {
            let mut c = choice(0, Some(id), None);
            if let Some(a) = c.alternatives.iter_mut().find(|a| a.index == 1) {
                a.why = Some(format!("not chosen: {why}"));
            }
            ir.choices.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests over hand-built IRs (`crate::testing::IrBuilder`) and small
    //! documents. An operation is read from the table, never spelled here.
    use super::*;
    use crate::ir::spec_row;
    use crate::testing::IrBuilder;

    const DIGEST: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
    const OTHER: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";

    fn doc(text: &str) -> Doc {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("workspace.yaml")).unwrap()
    }

    fn op_of(path: &str) -> String {
        spec_row(path).and_then(|r| r.op).unwrap()
    }

    /// A workspace with prose in every place prose goes.
    const WS: &str = "\
name: desk
description: A desk that answers hard questions with care and patience.
agents:
  solver:
    description: Answers a hard question by several careful attempts.
    instructions: Work the question through from the very beginning every time.
    model: model-a
    loop: tries
    uses: [records, a-skill]
    team: {helper: Looks the records up for the solver when asked.}
    teamwork: {starts: all-at-once, waits-for: everyone}
    limits: {steps-at-most: 6, tool-calls-at-most: 4, finishes-within: 30s}
  helper:
    instructions: Read back what the record says and nothing more than that.
    model: model-b
  base-one:
    base: yes
    instructions: Never run on its own, only ever built upon by others.
tools:
  records: {description: The records a question may name in its text.}
loops:
  tries:
    description: Try a few times over and then settle on the answer.
    starts-at: attempt
    steps:
      attempt:
        does: think
        forks: yes
        says: Work the whole question through from the beginning again.
        at-most: 3
        then: {answered: attempt, too-many-times: settle}
      settle:
        does: answer
        says: Give the answer most of the attempts reached in the end.
        then: {answered: done}
workflows:
  both:
    description: Asks both of them at once and keeps both of the answers.
    steps:
      ask:
        does: together
        steps:
          one: {does: call, call: solver}
          two: {does: call, call: helper}
        then: {answered: reply}
      reply: {does: answer}
";

    /// Every prose string of `n`: a text of three words or more.
    fn prose(n: &Doc, out: &mut Vec<String>) {
        match &n.value {
            pact_doc::Value::Str(s) if s.split_whitespace().count() > 2 => out.push(s.trim().to_string()),
            pact_doc::Value::List(l) => l.iter().for_each(|i| prose(i, out)),
            pact_doc::Value::Map(m) => m.values().for_each(|e| prose(&e.node, out)),
            _ => {}
        }
    }

    fn resolve<'a>(n: &'a Doc, path: &str) -> Option<&'a Doc> {
        if path.is_empty() {
            return Some(n);
        }
        path.split('.').try_fold(n, |n, k| n.get(k))
    }

    /// Mutation measured: copying a stage's `says:` into its attributes
    /// fails the "no prose" half; keeping base agents fails the count.
    #[test]
    fn every_l0_node_is_a_reference_that_resolves_and_holds_no_text() {
        let ws = doc(WS);
        let mut ir = Ir::new("d", crate::ir::Key::default());
        let agents = l0(&mut ir, "desk", DIGEST, &ws, &AgentOps::read());
        assert_eq!(agents.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["helper", "solver"], "a base agent is never run");
        let l0: Vec<&Node> = ir.at_level(Level::L0);
        assert!(l0.len() >= 9, "{:?}", l0.iter().map(|n| &n.id).collect::<Vec<_>>());
        for n in &l0 {
            let r = n.provenance.reference.as_ref().unwrap_or_else(|| panic!("{} has no reference", n.id));
            assert_eq!((r.workspace.as_str(), r.digest.as_str()), ("desk", DIGEST));
            assert_eq!(n.id, l0_id("desk", &r.path));
            assert!(resolve(&ws, &r.path).is_some(), "{} does not resolve in the workspace", r.path);
            assert_eq!(n.namespace, NAMESPACE);
        }
        for h in &ir.hyperedges {
            let r = h.provenance.reference.as_ref().unwrap();
            assert!(r.path.starts_with("agents.") || r.path.starts_with("loops.") || r.path.starts_with("workflows."), "{}", r.path);
        }
        let mut texts = Vec::new();
        prose(&ws, &mut texts);
        assert!(texts.len() >= 10);
        let printed = serde_json::to_string(&ir.to_json()).unwrap();
        for t in &texts {
            assert!(!printed.contains(t.as_str()), "the IR copies the workspace's text: {t}");
        }
        let solver = ir.node(&l0_id("desk", "agents.solver")).unwrap();
        assert_eq!(solver.attrs["tools"], json!(["records"]), "a skill is no tool");
        assert_eq!(solver.attrs["ceilings"], json!({"steps-at-most": 6, "tool-calls-at-most": 4}));
        let s = agents.iter().find(|a| a.name == "solver").unwrap();
        assert_eq!(s.start, ["agents.solver.instructions", "tools.records"]);
        assert_eq!(s.ceilings.keys().collect::<Vec<_>>(), ["steps-at-most", "tool-calls-at-most"]);
    }

    /// Mutation measured: dropping the `then` edges fails this.
    #[test]
    fn the_control_words_become_control_hyperedges() {
        let ws = doc(WS);
        let mut ir = Ir::new("d", crate::ir::Key::default());
        l0(&mut ir, "desk", DIGEST, &ws, &AgentOps::read());
        let edge = |id: &str| ir.hyperedge(id).unwrap_or_else(|| panic!("no {id}: {:?}", ir.hyperedges.iter().map(|h| &h.id).collect::<Vec<_>>()));
        let attempt = l0_id("desk", "loops.tries.steps.attempt");
        let settle = l0_id("desk", "loops.tries.steps.settle");
        let seq = edge(&format!("{attempt}/then/too-many-times"));
        assert_eq!((seq.kind, seq.control), (EdgeKind::Control, Some(Control::Sequence)));
        assert_eq!(seq.pins["to"], std::slice::from_ref(&settle));
        assert_eq!(edge(&format!("{attempt}/at-most")).control, Some(Control::Loop));
        let fork = edge(&format!("{attempt}/together"));
        assert_eq!((fork.control, fork.attrs.get("width")), (Some(Control::Fork), Some(&json!(3))));
        assert!(ir.hyperedge(&format!("{settle}/then/answered")).is_none(), "`done` is an end, not a step");
        let ask = l0_id("desk", "workflows.both.steps.ask");
        let wf = edge(&format!("{ask}/together"));
        assert_eq!(wf.pins["branches"], [l0_id("desk", "workflows.both.steps.ask.steps.one"), l0_id("desk", "workflows.both.steps.ask.steps.two")]);
        let solver = l0_id("desk", "agents.solver");
        assert_eq!(edge(&format!("{solver}/together")).pins["branches"], [l0_id("desk", "agents.helper")]);
        let join = edge(&format!("{solver}/waits-for"));
        assert_eq!((join.control, join.attrs.get("waits-for")), (Some(Control::Join), Some(&json!("everyone"))));
        assert!(ir.hyperedges.iter().all(|h| h.level == Some(Level::L0)));
    }

    /// Mutation measured: referencing a shipped stage at the workspace's
    /// digest fails this. (A loop added to `spec/loops/` and not compiled in
    /// fails the folder comparison.)
    #[test]
    fn a_shipped_loop_is_referenced_into_the_file_pact_ships() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/loops");
        let mut on_disk: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".yaml").map(str::to_string))
            .collect();
        on_disk.sort();
        assert_eq!(shipped_loop_names(), on_disk, "every loop `pact` ships is compiled in");
        let ws = doc("name: desk\nagents:\n  solver:\n    instructions: Answer it.\n    loop: pact:loop/answer-more-than-once\n");
        let mut ir = Ir::new("d", crate::ir::Key::default());
        l0(&mut ir, "desk", DIGEST, &ws, &AgentOps::read());
        let (file, digest) = shipped("answer-more-than-once").unwrap();
        let n = ir.node(&l0_id("desk", "pact:loop/answer-more-than-once.steps.attempt")).unwrap();
        let r = n.provenance.reference.as_ref().unwrap();
        assert_eq!((r.path.as_str(), r.digest.as_str()), ("pact:loop/answer-more-than-once.steps.attempt", digest.as_str()));
        assert_ne!(digest, DIGEST);
        assert!(resolve(&file, "steps.attempt").is_some());
        assert_eq!(n.attrs["at-most"], json!(3));
        let mut unknown = Ir::new("d", crate::ir::Key::default());
        l0(&mut unknown, "desk", DIGEST, &doc("name: desk\nagents:\n  a: {loop: pact:loop/no-such}\n"), &AgentOps::read());
        assert!(unknown.notes.iter().any(|n| n.contains("no-such")));
    }

    fn agent(ceilings: &[(&str, &str)]) -> AgentL0 {
        AgentL0 {
            name: "solver".into(),
            id: l0_id("desk", "agents.solver"),
            tools: vec![("records".into(), l0_id("desk", "tools.records"))],
            start: vec!["agents.solver.instructions".into(), "tools.records".into()],
            ceilings: ceilings.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        }
    }

    fn call(served_by: &[&str], reuse_known: bool) -> CallFacts {
        CallFacts {
            id: call_id("desk", "solver", "model-a"),
            agent: agent(&[("steps-at-most", "attempts"), ("tool-calls-at-most", "tool-calls"), ("tokens-at-most", "tokens")]),
            model: "model-a".into(),
            served_by: served_by.iter().map(|s| s.to_string()).collect(),
            demand: json!({"reuse": if reuse_known { json!({"typical": 2100}) } else { Value::Null }, "promises": {"finishes-within": "8s"}}),
            reuse_known,
            media: vec!["text-tokens".into()],
        }
    }

    /// Mutation measured: lowering a call whatever its row's `served-by`
    /// says, or billing tool calls at the route, fails this.
    #[test]
    fn a_call_is_lowered_onto_the_route_only_when_this_deployment_serves_it() {
        let admits = op_of("route.admits");
        let base = IrBuilder::new("dep").node("dep#route", Level::L2, &admits).build();
        let ops = AgentOps::read();

        let mut ir = base.clone();
        let c = call(&["other"], true);
        add_call(&mut ir, &c, &ops);
        let route = route_of(&ir, "dep#route", "dep");
        lower_call(&mut ir, "dep", &route, &c);
        assert_eq!(ir.realised_by(&c.id).len(), 0);
        assert!(ir.notes.iter().any(|n| n.starts_with("a call this deployment does not serve")), "{:?}", ir.notes);
        let from_agent = ir.realised_by(&c.agent.id);
        assert_eq!(from_agent.len(), 1, "L0 → L1 is made whoever serves the call");
        assert_eq!(from_agent[0].obligation, Obligation::Exact);
        assert_eq!(from_agent[0].meters.len(), 3, "every ceiling the agent writes crosses into its call");

        let mut ir = base.clone();
        let c = call(&["dep", "other"], true);
        add_call(&mut ir, &c, &ops);
        let route = route_of(&ir, "dep#route", "dep");
        lower_call(&mut ir, "dep", &route, &c);
        let l = ir.realised_by(&c.id);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].to.clone(), l[0].obligation), (vec!["dep#route".to_string()], Obligation::Exact));
        assert_eq!(l[0].meters, BTreeMap::from([("steps-at-most".into(), "attempts".into()), ("tokens-at-most".into(), "tokens".into())]));
        assert!(l[0].assumes.iter().any(|a| a.contains("tool-calls-at-most")), "an unbilled ceiling says why");
        assert_eq!(l[0].origin.get(MODEL_ORIGIN).map(String::as_str), Some(MODEL_ORIGIN));
        let n = ir.node(&c.id).unwrap();
        assert_eq!((n.level, n.status, n.namespace.as_str()), (Level::L1, Status::Derived, NAMESPACE));
        assert_eq!(n.attrs["served-by"], json!(["dep", "other"]));

        // No route node: every L2 node of the deployment, and none of another's.
        let chooses = op_of("route.chooses-by.load");
        let ir = IrBuilder::new("dep")
            .node("dep#route/admission", Level::L2, &admits)
            .node("dep#route/chooser/load", Level::L2, &chooses)
            .node("dep-b#route/admission", Level::L2, &admits)
            .build();
        assert_eq!(route_of(&ir, "dep#route", "dep"), ["dep#route/admission", "dep#route/chooser/load"]);
        let mut empty = IrBuilder::new("dep").build();
        let c = call(&["dep"], true);
        add_call(&mut empty, &c, &ops);
        lower_call(&mut empty, "dep", &[], &c);
        assert!(empty.realised_by(&c.id).is_empty());
        assert!(empty.notes.iter().any(|n| n.contains("no L2 node")));
    }

    /// Mutation measured: calling an unknown reuse `stable` fails this.
    #[test]
    fn the_prompt_cache_edge_pins_the_start_and_the_prefix_keeps() {
        let keep = op_of("keeps.prompts");
        let base = IrBuilder::new("dep").node("dep#keep/prompts", Level::L3, &keep).build();
        let keeps = vec![("dep#keep/prompts".to_string(), "tenant".to_string()), ("dep#keep/absent".to_string(), "caller".to_string())];
        let mut ir = base.clone();
        let c = call(&["dep"], true);
        shares_prefix(&mut ir, "dep", &c, &keeps);
        let h = ir.hyperedge(&format!("{}/shares-prefix", c.id)).unwrap();
        assert_eq!(h.kind, EdgeKind::SharesPrefix);
        assert_eq!(h.pins["keeps"], ["dep#keep/prompts"]);
        assert_eq!(h.pins["start"], [l0_id("desk", "agents.solver"), l0_id("desk", "tools.records")]);
        assert_eq!(h.pins["call"], std::slice::from_ref(&c.id));
        assert_eq!(h.attrs["stability"], json!("stable"));
        assert_eq!(h.attrs["salt"], json!({"prompts": "tenant"}));
        assert_eq!(h.attrs["stable-start"], json!(["agents.solver.instructions", "tools.records"]));

        let mut ir = base.clone();
        shares_prefix(&mut ir, "dep", &call(&["dep"], false), &keeps);
        let h = &ir.hyperedges[0];
        assert_eq!(h.attrs["stability"], json!("unknown"), "unknown reuse is never stable");
        assert!(!h.attrs.contains_key("reuse"));

        let mut none = IrBuilder::new("dep").build();
        shares_prefix(&mut none, "dep", &call(&["dep"], true), &keeps);
        assert!(none.hyperedges.is_empty());
        assert!(none.notes.iter().any(|n| n.contains("found by a prefix")));
    }

    fn forked(ir: IrBuilder) -> Ir {
        let ask = op_of("work.attempt");
        let stage = l0_id("desk", "loops.tries.steps.attempt");
        let agent_op = AgentOps::read().op("loop-stage").unwrap().to_string();
        ir.node(&stage, Level::L0, &agent_op)
            .attr(&stage, "forks", json!("yes"))
            .node("dep#work/read-input", Level::L3, &ask)
            .node("dep#work/attempt", Level::L3, &ask)
            .control("dep#route/then/read-input->attempt/together", Control::Fork, &[("from", &["dep#work/read-input"]), ("to", &["dep#work/attempt"])])
            .build()
    }

    fn served(digest: &str, rewrite: Option<&str>) -> ServedAs {
        ServedAs {
            binding: "desk".into(),
            agent: "solver".into(),
            stage: "loops.tries.steps.attempt".into(),
            workspace_digest: digest.into(),
            rewrite: rewrite.map(str::to_string),
        }
    }

    /// Mutation measured: not comparing the binding's digest with the
    /// workspace's (so a moved stage is lowered) fails this.
    #[test]
    fn a_served_loop_is_lowered_through_the_fork_unless_the_workspace_moved() {
        let stage = l0_id("desk", "loops.tries.steps.attempt");

        let mut ir = forked(IrBuilder::new("dep"));
        serve_loop(&mut ir, "dep", "desk", DIGEST, &served(DIGEST, None), None, Ok(()));
        let l = ir.realised_by(&stage);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].to, ["dep#work/attempt", "dep#work/read-input"]);
        assert_eq!(l[0].skipped, [Level::L1, Level::L2]);
        assert_eq!(l[0].obligation, Obligation::Approximate);
        assert!(l[0].meters.is_empty() && l[0].origin.is_empty());
        let c = ir.choice(&format!("{stage}/served-as")).unwrap();
        assert_eq!(c.chosen, Some(1));
        assert_eq!(c.alternatives[1].value, "served by dep");
        assert_eq!(c.alternatives[1].lowering.as_deref(), Some(l[0].id.as_str()));
        assert_eq!(c.alternatives[0].value, RUNS_ITS_LOOP);
        assert!(ir.refusals.is_empty());

        let terms = RewriteTerms::of(
            "vote",
            &pact_doc::parse_yaml(
                "obligation: refines-within\nwithin: 0.02\nmeters: {steps-at-most: attempts, tokens-at-most: tokens}\norigin: {model: model}\n",
                camino::Utf8Path::new("rewrites/vote.yaml"),
            )
            .unwrap(),
        );
        let mut ir = forked(IrBuilder::new("dep"));
        serve_loop(&mut ir, "dep", "desk", DIGEST, &served(DIGEST, Some("vote")), Some(&terms), Ok(()));
        let l = ir.realised_by(&stage)[0].clone();
        assert_eq!(l.obligation, Obligation::RefinesWithin(0.02));
        assert_eq!(l.meters.get("steps-at-most").map(String::as_str), Some("attempts"));
        assert_eq!(l.origin.get("model").map(String::as_str), Some("model"));

        let mut ir = forked(IrBuilder::new("dep"));
        serve_loop(&mut ir, "dep", "desk", DIGEST, &served(OTHER, None), None, Ok(()));
        assert!(ir.realised_by(&stage).is_empty(), "a moved workspace's stage is not lowered");
        assert_eq!(ir.refusals.len(), 1);
        let r = &ir.refusals[0];
        assert_eq!(r.rule, A_REFERENCE_WHOSE_WORKSPACE_MOVED);
        assert!(r.wanted.contains(OTHER) && r.available.contains(DIGEST), "{} / {}", r.wanted, r.available);
        assert!(r.fact.contains(OTHER) && r.fact.contains(DIGEST), "{}", r.fact);
        assert_eq!(r.at.as_deref(), Some("bindings/desk.yaml"));
        let c = ir.choice(&format!("{stage}/served-as")).unwrap();
        assert_eq!(c.chosen, Some(0), "the agent runs its own loop");
        assert!(!c.alternatives[1].legal);

        let mut unforked = IrBuilder::new("dep").node(&stage, Level::L0, AgentOps::read().op("loop-stage").unwrap()).attr(&stage, "forks", json!("yes")).build();
        serve_loop(&mut unforked, "dep", "desk", DIGEST, &served(DIGEST, None), None, Ok(()));
        assert!(unforked.lowerings.is_empty() && unforked.choices.is_empty());
        assert!(unforked.notes.iter().any(|n| n.contains("no fork")));
    }

    /// A served stage is chosen only when a verdict vouches for its served
    /// form; one that does not fork, or may call a tool, is never lowered and
    /// the agent runs it. Mutation measured: choosing 1 whatever `vouched`
    /// says fails the first half; not reading the stage's `forks` (or its
    /// `then:`) fails the second.
    #[test]
    fn a_served_stage_is_chosen_only_when_vouched_for_and_only_when_it_forks_and_calls_no_tool() {
        let stage = l0_id("desk", "loops.tries.steps.attempt");
        let mut ir = forked(IrBuilder::new("dep"));
        serve_loop(&mut ir, "dep", "desk", DIGEST, &served(DIGEST, None), None, Err("no verdict".into()));
        assert_eq!(ir.realised_by(&stage).len(), 1, "the served form stays an alternative");
        let c = ir.choice(&format!("{stage}/served-as")).unwrap();
        assert_eq!(c.chosen, Some(0), "no verdict vouches for it: the agent runs its loop");
        assert!(c.alternatives[1].legal && c.alternatives[1].why.as_deref().is_some_and(|w| w.contains("no verdict")));

        let sequential = |attrs: &[(&str, Value)]| {
            let mut b = IrBuilder::new("dep")
                .node(&stage, Level::L0, AgentOps::read().op("loop-stage").unwrap())
                .node("dep#work/attempt", Level::L3, &op_of("work.attempt"))
                .control("dep#route/then/read-input->attempt/together", Control::Fork, &[("to", &["dep#work/attempt"])]);
            for (k, v) in attrs {
                b = b.attr(&stage, k, v.clone());
            }
            let mut ir = b.build();
            serve_loop(&mut ir, "dep", "desk", DIGEST, &served(DIGEST, None), None, Ok(()));
            ir
        };
        for (ir, rule) in [
            (sequential(&[]), pact_loader::serving::pushdown::STAGE_DOES_NOT_FORK),
            (sequential(&[("forks", json!("yes")), ("then", json!(["answered", "used-a-tool"]))]), pact_loader::serving::pushdown::CALLS_TOOLS),
        ] {
            assert!(ir.realised_by(&stage).is_empty(), "never lowered");
            assert_eq!(ir.refusals.iter().map(|r| r.rule).collect::<Vec<_>>(), [rule]);
            assert_eq!(ir.choice(&format!("{stage}/served-as")).unwrap().chosen, Some(0), "the agent runs its loop");
        }
    }

    /// Mutation measured: reading an absent obligation as `exact` fails this.
    #[test]
    fn a_rewrites_obligation_is_read_as_written_and_absent_means_approximate() {
        let read = |t: &str| RewriteTerms::of("r", &pact_doc::parse_yaml(t, camino::Utf8Path::new("r.yaml")).unwrap());
        assert_eq!(read("obligation: exact\n").obligation, Obligation::Exact);
        assert_eq!(read("description: x\n").obligation, Obligation::Approximate);
        assert_eq!(read("obligation: refines-within\n").obligation, Obligation::Approximate, "no margin does not read");
    }

    /// Mutation measured: encoding the shipped prefix like a key fails this.
    #[test]
    fn ids_are_the_workspace_and_the_path() {
        assert_eq!(l0_id("desk", ""), "desk@ws#");
        assert_eq!(l0_id("desk", "agents.a/b"), "desk@ws#agents.a%2Fb");
        assert_eq!(l0_id("desk", "pact:loop/standard.steps.think"), "desk@ws#pact:loop/standard.steps.think");
        assert_eq!(call_id("desk", "solver", "org/model"), "desk@ws#call/solver/org%2Fmodel");
    }
}
