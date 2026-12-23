//! Matching rewrite records against an IR (S3).
//!
//! For each record that is not `research` (a research rewrite is checked and
//! never enumerated), and each node of the IR in id order:
//!
//! 1. **The match.** The node's op is `matches.node`; its level is
//!    `matches.level` and its kind `matches.kind` when they are written; it
//!    holds each of `matches.attrs` (a value compared as written: `yes` is a
//!    yes). The pool it runs on is the pool its id is under
//!    (`<d>#pool/<p>/…`), or, for a work (`<d>#work/<w>`), each pool of the
//!    deployment whose `runs:` (else `can-run:`) names it, in name order; the
//!    pool holds each of `matches.pool-has` (a fact read as
//!    `pact_loader::serving::rewrites::read_fact` reads it, equal to the value
//!    written, or there at all for `present`).
//! 2. **The names.** Each of `binds` is resolved: `matched.node` the node's
//!    id, `matched.pool` the pool's name, `matched.work` the work's name (or
//!    the one work the pool runs), `matched.deployment` the deployment's,
//!    for an L0 match `matched.agent` the agent it is (or whose loop the
//!    stage is a step of — one agent, never a guess), `matched.model` the
//!    model that agent calls, `matched.path` its path in the workspace (as a
//!    binding's `served-as.loop` holds it) and `matched.workspace-digest`
//!    the workspace's digest,
//!    `fact.<path>` the fact as recorded, `observed.<attr>` the node's
//!    attribute `observed.<attr>`, `record.<subject>/<name>.<path>` that
//!    field of that record. A name that resolves to nothing makes no
//!    candidate.
//! 3. **The conditions.** Every atom must hold. A fact atom reads the fact; a
//!    measured atom reads the one sample of that name and statistic, at that
//!    quantile, over exactly that window, measured on the deployment's
//!    revision (the IR's lock, its first twelve hex digits, as
//!    `pact_loader::serving::lock::Lock::short`). A missing sample, a `null`
//!    value, samples that disagree, an unlocked IR, or a value that is not a
//!    number is **unknown**, and unknown never holds.
//! 4. **The patch.** Every `bind:<name>` (a value, or a key of a map) is
//!    replaced by the value bound, as it is; nothing is computed. The first
//!    pool (in name order) for which all of this holds gives the candidate:
//!    one per (rewrite, node).
//!
//! Candidates are sorted by id. Nothing here reads a clock, the environment
//! or a file, and no branch reads a rewrite's or a record's name.

use std::collections::BTreeMap;

use pact_control::observed::MetricSample;
use pact_doc::Node;
use pact_loader::serving::rewrites::{FACT, Read, Reference, bound_name, deployment_named, read_fact, reference};
use pact_loader::serving::{Catalogue, at, text_of, words};
use serde_json::Value;

use super::{Candidate, Compare, Condition, Into as Target, Patch, RewriteRecord, Verdict};
use crate::ir::{Ir, Node as IrNode};

/// A fact read off the matched node: `observed.<attr>`.
const OBSERVED_HEAD: &str = "observed.";

/// How measured conditions are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Load {
    /// From the samples given: what `enumerate` does.
    Read,
    /// Taken to hold: what a fixture check does, which fixes the shape and
    /// not the load (it reports each atom it assumed).
    Assumed,
}

pub(super) fn enumerate(ir: &Ir, cat: &Catalogue, metrics: &[MetricSample]) -> Vec<Candidate> {
    let (records, _) = super::records(cat);
    let records: Vec<RewriteRecord> = records.into_iter().filter(|r| !pact_loader::serving::research::never_bound(&r.status)).collect();
    enumerate_with(ir, cat, &records, metrics, Load::Read)
}

/// The candidates `records` give on `ir` (whatever their status: the caller
/// leaves out what it must).
pub(super) fn enumerate_with(ir: &Ir, cat: &Catalogue, records: &[RewriteRecord], metrics: &[MetricSample], load: Load) -> Vec<Candidate> {
    let deployment = deployment_named(cat, &ir.deployment);
    let revision = ir.key.lock.as_deref().map(short);
    let mut out: Vec<Candidate> = Vec::new();
    for record in records {
        for node in &ir.nodes {
            if !matched(record, node) {
                continue;
            }
            for pool in pools_for(node, deployment) {
                let ctx = Ctx { cat, deployment, pool: pool.as_deref(), node, ir };
                if let Some(c) = candidate(record, &ctx, metrics, revision.as_deref(), load) {
                    out.push(c);
                    break;
                }
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

/// What one (node, pool) is read against.
struct Ctx<'a> {
    cat: &'a Catalogue<'a>,
    deployment: Option<&'a Node>,
    pool: Option<&'a str>,
    node: &'a IrNode,
    ir: &'a Ir,
}

impl Ctx<'_> {
    fn fact(&self, path: &str) -> Read {
        // An observed attribute of the matched node (L5/L6 from a profile, O
        // from an observed state): read off the node, never guessed.
        if let Some(attr) = path.strip_prefix(OBSERVED_HEAD) {
            return match attr_at(&self.node.attrs, path) {
                Some(v) if !v.is_null() => Read::Value(v.clone()),
                _ => Read::Missing(format!("the node observed no '{attr}'")),
            };
        }
        match self.deployment {
            Some(d) => read_fact(self.cat, d, self.pool, path),
            None => Read::Unknown(format!("the catalogue holds no deployment '{}'", self.ir.deployment)),
        }
    }

    /// The work matched: the node's own, or the one work its pool runs.
    fn work(&self) -> Option<String> {
        if let Some(w) = segment(&self.node.id, "work") {
            return Some(w);
        }
        let pool = self.deployment?.get("pools")?.get(self.pool?)?;
        let runs = words(pool.get("runs"));
        (runs.len() == 1).then(|| runs[0].clone())
    }
}

/// The first twelve hex digits of a lock's digest: a revision's label.
fn short(lock: &str) -> String {
    lock.strip_prefix("sha256:").unwrap_or(lock).chars().take(12).collect()
}

/// `%XX` back to its byte (the ids' encoding).
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The key of the first `<kind>/<key>` segment of an id after its `#`.
fn segment(id: &str, kind: &str) -> Option<String> {
    let (_, rest) = id.split_once('#')?;
    let key = rest.strip_prefix(kind)?.strip_prefix('/')?;
    let key = key.split(['/', ':']).next().filter(|k| !k.is_empty())?;
    Some(decode(key))
}

/// The pools a node runs on, in name order; one `None` when it runs on none.
fn pools_for(node: &IrNode, deployment: Option<&Node>) -> Vec<Option<String>> {
    if let Some(p) = segment(&node.id, "pool") {
        return vec![Some(p)];
    }
    let (Some(w), Some(pools)) = (segment(&node.id, "work"), deployment.and_then(|d| d.get("pools")).and_then(Node::as_map)) else {
        return vec![None];
    };
    let running = |field: &str| -> Vec<Option<String>> {
        let mut v: Vec<Option<String>> = pools.iter().filter(|(_, e)| words(e.node.get(field)).contains(&w)).map(|(p, _)| Some(p.clone())).collect();
        v.sort();
        v
    };
    let runs = running("runs");
    let pools = if runs.is_empty() { running("can-run") } else { runs };
    if pools.is_empty() { vec![None] } else { pools }
}

/// A JSON value as the words it is written in: text trimmed, a yes/no as
/// `yes`/`no`, a number as its digits.
fn plain(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Bool(b) => Some(if *b { "yes" } else { "no" }.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A value as a number: a number, text that reads as one, or a length of
/// time (in seconds).
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok().or_else(|| pact_control::duration(s).map(|d| d.as_secs_f64())),
        _ => None,
    }
}

/// Whether two values are the same value: equal as numbers when both are
/// numbers, else equal as written.
fn same(a: &Value, b: &Value) -> bool {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x == y,
        _ => plain(a).is_some() && plain(a) == plain(b),
    }
}

/// The attribute at a dotted path: a key written whole (`observed.x`), or a
/// key and a path inside its value.
fn attr_at<'a>(attrs: &'a BTreeMap<String, Value>, path: &str) -> Option<&'a Value> {
    if let Some(v) = attrs.get(path) {
        return Some(v);
    }
    let segments: Vec<&str> = path.split('.').collect();
    for take in (1..segments.len()).rev() {
        if let Some(v) = attrs.get(&segments[..take].join(".")) {
            let mut here = v;
            let mut rest = &segments[take..];
            'down: while !rest.is_empty() {
                let Value::Object(o) = here else { break };
                for n in (1..=rest.len()).rev() {
                    if let Some(next) = o.get(&rest[..n].join(".")) {
                        here = next;
                        rest = &rest[n..];
                        continue 'down;
                    }
                }
                break;
            }
            if rest.is_empty() {
                return Some(here);
            }
        }
    }
    None
}

fn matched(record: &RewriteRecord, node: &IrNode) -> bool {
    let m = &record.matches;
    let text = |k: &str| m.get(k).and_then(plain);
    if text("node").as_deref() != Some(node.op.as_str()) {
        return false;
    }
    if let Some(level) = text("level")
        && level != node.level.word()
    {
        return false;
    }
    if let Some(kind) = text("kind")
        && node.kind.as_deref() != Some(kind.as_str())
    {
        return false;
    }
    m.get("attrs").and_then(Value::as_object).into_iter().flatten().all(|(k, want)| attr_at(&node.attrs, k).is_some_and(|v| same(v, want)))
}

fn candidate(record: &RewriteRecord, ctx: &Ctx, metrics: &[MetricSample], revision: Option<&str>, load: Load) -> Option<Candidate> {
    for (fact, want) in record.matches.get("pool-has").and_then(Value::as_object).into_iter().flatten() {
        let Read::Value(v) = ctx.fact(fact) else { return None };
        if plain(want).as_deref() != Some("present") && !same(&v, want) {
            return None;
        }
    }
    let mut bindings: BTreeMap<String, Value> = BTreeMap::new();
    for (name, text) in &record.binds {
        bindings.insert(name.clone(), bind(ctx, &reference(text)?)?);
    }
    let mut conditions = Vec::new();
    for c in &record.applies_when {
        let v = verdict(c, ctx, metrics, revision, load);
        if v != Verdict::Holds {
            return None;
        }
        conditions.push((c.text(), v));
    }
    let produces = &record.produces;
    let into = Target::from_word(produces.get("into").and_then(plain).as_deref().unwrap_or_default())?;
    let body = instantiate(produces.get("patch")?, &bindings)?;
    let target = match into {
        Target::Deployment => ctx.ir.deployment.clone(),
        Target::Record => produces.get("record").and_then(plain)?,
        Target::Workspace => ctx.node.provenance.reference.as_ref()?.workspace.clone(),
        Target::Binding => {
            let workspace = &ctx.node.provenance.reference.as_ref()?.workspace;
            let mut names: Vec<&String> = ctx
                .cat
                .bindings()
                .into_iter()
                .flatten()
                .filter(|(_, e)| e.node.get("workspace").and_then(text_of).as_deref() == Some(workspace.as_str()))
                .map(|(n, _)| n)
                .collect();
            names.sort();
            names.first().map(|n| (*n).clone())?
        }
    };
    Some(Candidate {
        id: format!("{}@{}", record.name, ctx.node.id),
        rewrite: record.name.clone(),
        node: ctx.node.id.clone(),
        level: ctx.node.level,
        bindings,
        conditions,
        patch: Patch::new(into, target, body),
        obligation: record.obligation,
    })
}

/// The value a reference is bound to; `None` when it resolves to nothing.
fn bind(ctx: &Ctx, r: &Reference) -> Option<Value> {
    match r {
        Reference::Node => Some(Value::String(ctx.node.id.clone())),
        Reference::Pool => ctx.pool.map(|p| Value::String(p.to_string())),
        Reference::Work => ctx.work().map(Value::String),
        Reference::Deployment => Some(Value::String(ctx.ir.deployment.clone())),
        Reference::Agent => agent_of(ctx.ir, ctx.node).map(|a| Value::String(agent_name(a))),
        Reference::Model => agent_of(ctx.ir, ctx.node).and_then(|a| a.attrs.get("model")).filter(|v| v.is_string()).cloned(),
        Reference::Path => ctx.node.provenance.reference.as_ref().map(|r| Value::String(r.path.clone())),
        Reference::WorkspaceDigest => workspace_digest(ctx.ir, ctx.node).map(Value::String),
        Reference::Fact(path) => match ctx.fact(path) {
            Read::Value(v) => Some(v),
            _ => None,
        },
        Reference::Observed(attr) => attr_at(&ctx.node.attrs, &format!("observed.{attr}")).filter(|v| !v.is_null()).cloned(),
        Reference::Record { subject, name, path } => {
            at(ctx.cat.records(subject, name)?, path).map(Node::to_json).filter(|v| !v.is_null())
        }
    }
}

/// The L0 agent node an L0 match is, or whose loop the matched stage is a
/// step of: one agent, or none when no agent's or several agents' loop it is
/// (a name is never guessed).
fn agent_of<'a>(ir: &'a Ir, node: &'a IrNode) -> Option<&'a IrNode> {
    let r = node.provenance.reference.as_ref()?;
    if r.path.strip_prefix("agents.").is_some_and(|a| !a.contains('.')) {
        return Some(node);
    }
    // `loops.<loop>.steps.<stage>`, or a shipped loop's
    // `pact:loop/<name>.steps.<stage>` (whose agents write that word).
    let rest = r.path.strip_prefix("loops.").unwrap_or(&r.path);
    let (loop_name, _) = rest.split_once(".steps.")?;
    let mut agents = ir.nodes.iter().filter(|n| {
        n.level == crate::ir::Level::L0
            && n.provenance.reference.as_ref().is_some_and(|x| x.workspace == r.workspace && x.path.starts_with("agents."))
            && n.attrs.get("loop").and_then(Value::as_str) == Some(loop_name)
    });
    match (agents.next(), agents.next()) {
        (Some(a), None) => Some(a),
        _ => None,
    }
}

/// An agent node's name: its path after `agents.`.
fn agent_name(agent: &IrNode) -> String {
    agent.provenance.reference.as_ref().and_then(|r| r.path.strip_prefix("agents.")).unwrap_or_default().to_string()
}

/// The digest of the workspace an L0 node is in: its workspace node's (the
/// empty path) — a shipped loop's stage is referenced into `pact`'s own file,
/// whose digest is not the workspace's.
fn workspace_digest(ir: &Ir, node: &IrNode) -> Option<String> {
    let r = node.provenance.reference.as_ref()?;
    ir.nodes
        .iter()
        .filter_map(|n| n.provenance.reference.as_ref())
        .find(|x| x.workspace == r.workspace && x.path.is_empty())
        .map(|x| x.digest.clone())
}

/// `patch` with every `bind:<name>` (a value, or a key) replaced by the value
/// bound. `None` when a name is not bound, or a key is bound to anything but
/// text, or two keys become one.
fn instantiate(patch: &Value, bindings: &BTreeMap<String, Value>) -> Option<Value> {
    match patch {
        Value::String(s) => match bound_name(s.trim()) {
            Some(n) => bindings.get(n).cloned(),
            None => Some(patch.clone()),
        },
        Value::Array(items) => items.iter().map(|i| instantiate(i, bindings)).collect::<Option<Vec<_>>>().map(Value::Array),
        Value::Object(o) => {
            let mut out = serde_json::Map::new();
            for (k, v) in o {
                let key = match bound_name(k.trim()) {
                    Some(n) => bindings.get(n)?.as_str()?.to_string(),
                    None => k.clone(),
                };
                if out.insert(key, instantiate(v, bindings)?).is_some() {
                    return None;
                }
            }
            Some(Value::Object(out))
        }
        _ => Some(patch.clone()),
    }
}

fn unknown(why: impl Into<String>) -> Verdict {
    Verdict::Unknown { why: why.into() }
}

fn verdict(c: &Condition, ctx: &Ctx, metrics: &[MetricSample], revision: Option<&str>, load: Load) -> Verdict {
    if let Some(fact) = &c.fact {
        return fact_verdict(c, ctx, fact);
    }
    let Some(metric) = &c.metric else {
        return unknown("the condition compares neither a fact nor a measured value");
    };
    if load == Load::Assumed {
        return Verdict::Holds;
    }
    let value = match sample(c, metric, metrics, revision) {
        Ok(v) => v,
        Err(why) => return unknown(why),
    };
    match &c.compare {
        Compare::Present(true) => Verdict::Holds,
        Compare::Present(false) => unknown("a measured value is held absent, and what is not measured is unknown"),
        Compare::Is(rhs) | Compare::MoreThan(rhs) | Compare::LessThan(rhs) => match right(ctx, rhs).as_ref().and_then(number) {
            Some(r) => compare(&c.compare, value, r),
            None => unknown(format!("'{rhs}' is not a number to hold '{metric}' against")),
        },
    }
}

/// The value of the one sample `c` reads.
fn sample(c: &Condition, metric: &str, metrics: &[MetricSample], revision: Option<&str>) -> Result<f64, String> {
    let Some(revision) = revision else {
        return Err(format!("the deployment is not locked, so no measured '{metric}' can be said to be of its revision"));
    };
    let (Some(statistic), Some(over)) = (&c.statistic, &c.over) else {
        return Err(format!("'{metric}' is read with no statistic or no window"));
    };
    let found: Vec<&MetricSample> = metrics
        .iter()
        .filter(|m| m.name == *metric && m.statistic == *statistic && m.at == c.at)
        .filter(|m| m.over.as_deref().is_some_and(|o| same_window(o, over)))
        .filter(|m| m.revision.as_deref() == Some(revision))
        .collect();
    let what = format!("{metric} {statistic}{} over {over} on revision {revision}", c.at.as_deref().map(|a| format!(" {a}")).unwrap_or_default());
    let Some(first) = found.first() else {
        return Err(format!("no sample of {what}"));
    };
    let Some(v) = first.value else {
        return Err(format!("the sample of {what} holds no value"));
    };
    if found.iter().any(|m| m.value != Some(v)) {
        return Err(format!("the samples of {what} disagree"));
    }
    Ok(v)
}

/// The same length of time: equal as lengths when both read as one, else
/// equal as written.
fn same_window(a: &str, b: &str) -> bool {
    match (pact_control::duration(a), pact_control::duration(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.trim() == b.trim(),
    }
}

/// The right-hand side of a comparison: a literal, or `fact:<path>` read.
fn right(ctx: &Ctx, rhs: &str) -> Option<Value> {
    match rhs.trim().strip_prefix(FACT) {
        Some(path) => match ctx.fact(path) {
            Read::Value(v) => Some(v),
            _ => None,
        },
        None => Some(Value::String(rhs.trim().to_string())),
    }
}

fn compare(how: &Compare, left: f64, right: f64) -> Verdict {
    let holds = match how {
        Compare::MoreThan(_) => left > right,
        Compare::LessThan(_) => left < right,
        Compare::Is(_) => left == right,
        Compare::Present(_) => true,
    };
    if holds { Verdict::Holds } else { Verdict::Fails }
}

fn fact_verdict(c: &Condition, ctx: &Ctx, fact: &str) -> Verdict {
    let read = ctx.fact(fact);
    let value = match (&c.compare, read) {
        (Compare::Present(want), Read::Value(_)) => return if *want { Verdict::Holds } else { Verdict::Fails },
        (Compare::Present(want), Read::Missing(_)) => return if *want { Verdict::Fails } else { Verdict::Holds },
        (_, Read::Unknown(why)) => return unknown(why),
        (_, Read::Missing(why)) => return unknown(why),
        (_, Read::Value(v)) => v,
    };
    let rhs = match &c.compare {
        Compare::Is(r) | Compare::MoreThan(r) | Compare::LessThan(r) => r,
        Compare::Present(_) => return Verdict::Holds,
    };
    let Some(r) = right(ctx, rhs) else {
        return unknown(format!("'{rhs}' reads as nothing"));
    };
    if let Compare::Is(_) = c.compare {
        return if same(&value, &r) { Verdict::Holds } else { Verdict::Fails };
    }
    match (number(&value), number(&r)) {
        (Some(l), Some(r)) => compare(&c.compare, l, r),
        _ => unknown(format!("'{fact}' and '{rhs}' are not both numbers")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: [`decode`] leaving `%2F` as written fails the
    /// second assertion; [`segment`] not stopping at `:` fails the third.
    #[test]
    fn an_id_names_its_work_and_pool() {
        assert_eq!(segment("d#pool/writers/unit", "pool").as_deref(), Some("writers"));
        assert_eq!(segment("d#work/a%2Fb", "work").as_deref(), Some("a/b"));
        assert_eq!(segment("d#work/w:in/kv", "work").as_deref(), Some("w"));
        assert_eq!(segment("d#route", "work"), None);
    }

    /// Mutation, measured: reading a key bound to a number as its digits
    /// (instead of refusing it) fails the last assertion; leaving a value's
    /// `bind:` in place fails the first.
    #[test]
    fn a_bound_name_is_replaced_as_it_is() {
        let b: BTreeMap<String, Value> = [("pool".to_string(), Value::from("writers")), ("width".to_string(), Value::from(8))].into();
        let p = serde_json::json!({"pools": {"bind:pool": {"unit": {"parallel": {"ep": "bind:width", "tp": null}}}}});
        assert_eq!(instantiate(&p, &b), Some(serde_json::json!({"pools": {"writers": {"unit": {"parallel": {"ep": 8, "tp": null}}}}})));
        assert_eq!(instantiate(&serde_json::json!({"x": "bind:other"}), &b), None);
        assert_eq!(instantiate(&serde_json::json!({"bind:width": 1}), &b), None);
    }

    /// Mutation, measured: comparing windows only as written fails the first
    /// assertion.
    #[test]
    fn a_window_is_the_same_length_however_it_is_written() {
        assert!(same_window("1h", "60m"));
        assert!(!same_window("1h", "5m"));
    }
}
