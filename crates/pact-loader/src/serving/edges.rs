//! **Derived edges** of the serving extension (docs/102
//! §4.2, docs/101 §6.3).
//!
//! A deployment does not list the hand-offs it needs; they follow from the
//! work, which pool runs it, the route and the kept state. Three families:
//!
//! | Family | Derived from | `from` → `to` | `payload` | `at` |
//! |---|---|---|---|---|
//! | cut | a route step whose two works run on different pools | pool → pool | the step's `carries:` | the route step |
//! | keep | a kept store that reaches wider than the unit of a pool that reads it, or is held by another pool (`home:`) | keep → pool | the keep's `kind` | the keep's key |
//! | unit | a `unit.parallel` axis above one whose engine token names a `collective` (a member's own `parallel` too) | pool → the same pool | the axis (`tp`) | the axis key |
//! | unit, between members | two members of one unit (`unit.members`): each passes work to each other one | member → member of the same pool ([`Edge::members`]) | what a route step between their works `carries:`, else nothing named | the sending member's key |
//!
//! each at two strengths: a **may**-edge where the pools' `can-run` (or, for
//! a keep, the work a reader can run) allows it, a **does**-edge where `runs`
//! and the route make it happen. A pair that does happen is listed twice, once
//! at each strength, because what a pool runs is always among what it can run.
//! A pool that leaves `can-run` out can run what it runs.
//!
//! **Cadence.** A cut edge happens as often as the coarser of its two works
//! hand on (`hands-on-every`, left out = once a `request`): a step from work
//! read once a request to work written every step is crossed once a request.
//! Whether a cadence may cross pools is the `cadences:` table of
//! `spec/serving-fit.yaml`, decided by [`crosses_pools`]; the order of the
//! words is read from the schema ([`super::cadence_order`]), never from here.
//!
//! **Readers of a keep.** Its `home:` pool; the `at:` pool of every scorer
//! whose `keeps:` names it, or, for a scorer with no `at:`, every pool that
//! runs the work a request starts at (that is where a request is matched to
//! what was kept for it); and only when no scorer names it and it has no home,
//! every pool whose engine lists its kind under `keeps:`.
//!
//! **Completion.** A written hand-off whose ends are the edge's ends (a keep
//! edge may also start at the keep's `home` pool; a unit edge is completed by
//! a hand-off `within:` the pool) and whose `carries` is the edge's payload or
//! left out; or a default an engine record gives with its source — the axis
//! token's `collective` for a unit edge, and the keep token's `in-place: yes`
//! for a keep read where it lies (a device tier inside the unit, and nothing
//! kept beyond the machine). A hand-off written `how: in-place` completes no
//! edge between two pools: one pool cannot read another's memory where it
//! lies.
//!
//! **Members of one unit.** A unit whose devices do different work
//! (`unit.members`, docs/102 §4.2, §7.6) is one failure domain, one rollout
//! and one count: its members pass work to each other inside it, at the
//! cadence the engine's `unit-members.<m>` token gives (`layer`, `step`, …),
//! which is why that cadence, finer than a pool boundary may be crossed at, is
//! allowed here. A member edge is completed inside the unit: by a hand-off
//! written `within:` the pool, else by the member token itself ([`completion`]).
//!
//! **Pools outside the deployment.** A pool written `outside: yes` is run by
//! somebody else. An edge into or out of it is derived as any other, so a
//! written hand-off to it is still needed by something and the cadence rule
//! still holds; but it needs no completion ([`needs_completion`]): the
//! deployment calls that pool the way any caller does, and nothing of the
//! deployment's carries the hop.
//!
//! **Engine-internal loops.** A route step on a cycle of `route.then` whose
//! works are all run by the same pools and all hand on finer than `request` is
//! not walked ([`walked`]): a draft–verify loop on one pool is the engine's own.

use pact_diag::Span;
use pact_doc::{Map, Node};

use super::capability::{Lookup, lookup};
use super::{Catalogue, Merged, cadence_order, text_of, words};

/// Which kind of edge (docs/102 §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Cut,
    Keep,
    Unit,
}

/// Whether the edge can happen or does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    May,
    Does,
}

/// One edge between two pools (or a kept store and a pool, or the devices of
/// one unit).
#[derive(Debug, Clone)]
pub struct Edge {
    pub family: Family,
    pub strength: Strength,
    /// The pool (or kept store) it leaves.
    pub from: String,
    /// The pool it arrives at.
    pub to: String,
    /// What it carries: the route step's `carries:` for a cut edge, the
    /// keep's `kind` for a keep edge, the axis for a unit edge.
    pub payload: Option<String>,
    /// How often, for a cut edge: the coarser of its two works'
    /// `hands-on-every`; for an edge between members, the sending member's
    /// `unit-members` cadence. `None` for keep and axis edges.
    pub cadence: Option<String>,
    /// The line it was derived from.
    pub at: Span,
    /// For a unit edge between two members of the pool's unit
    /// (`unit.members`): `(from member, to member)`. `None` otherwise.
    pub members: Option<(String, String)>,
}

/// What completes an edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completion {
    /// A written hand-off, by its name under `hand-offs:`.
    Written(String),
    /// A default an engine record gives, with its source.
    RecordDefault(String),
}

// ---------------------------------------------------------------------------
// Reading a deployment.

fn map_of<'a>(node: &'a Node, key: &str) -> Option<&'a Map> {
    node.get(key).and_then(Node::as_map)
}

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

/// The pools of a deployment, in the order written.
fn pools(d: &Node) -> Vec<(&String, &Node)> {
    map_of(d, "pools")
        .map(|m| m.iter().map(|(k, e)| (k, &e.node)).collect())
        .unwrap_or_default()
}

fn pool<'a>(d: &'a Node, name: &str) -> Option<&'a Node> {
    map_of(d, "pools")?.get(name).map(|e| &e.node)
}

/// The work a pool does now.
fn runs(p: &Node) -> Vec<String> {
    words(p.get("runs"))
}

/// The work a pool can do for as long as it runs; left out, what it runs.
fn can_run(p: &Node) -> Vec<String> {
    if p.get("can-run").is_some() {
        words(p.get("can-run"))
    } else {
        runs(p)
    }
}

/// Whether the pool is run by somebody else (`outside: yes`).
pub(crate) fn is_outside(p: &Node) -> bool {
    p.get("outside").and_then(text_of).as_deref() == Some("yes")
}

fn engine_of(p: &Node) -> Option<String> {
    text(p, "engine")
}

/// How often a work hands its result on; left out, once a `request`.
pub(crate) fn hands_on_every(d: &Node, work: &str) -> String {
    d.get("work")
        .and_then(|w| w.get(work))
        .and_then(|w| text(w, "hands-on-every"))
        .unwrap_or_else(|| "request".to_string())
}

/// The route's steps, `(from, to, the step)`.
pub(crate) fn steps(d: &Node) -> Vec<(String, String, &Node)> {
    d.get("route")
        .and_then(|r| r.get("then"))
        .and_then(Node::as_list)
        .map(|items| {
            items
                .iter()
                .filter_map(|s| Some((text(s, "from")?, text(s, "to")?, s)))
                .collect()
        })
        .unwrap_or_default()
}

/// The work a request may start at.
pub(crate) fn starts(d: &Node) -> Vec<String> {
    let route = d.get("route");
    let mut out: Vec<String> = route
        .and_then(|r| text(r, "starts-at"))
        .into_iter()
        .collect();
    out.extend(words(route.and_then(|r| r.get("also-starts-at"))));
    out
}

/// The written hand-offs, by name.
pub(crate) fn hand_offs(d: &Node) -> Vec<(&String, &Node)> {
    map_of(d, "hand-offs")
        .map(|m| m.iter().map(|(k, e)| (k, &e.node)).collect())
        .unwrap_or_default()
}

/// What a hand-off says it carries.
pub(crate) fn carries_of(h: &Node) -> Option<String> {
    text(h, "carries")
}

/// Whether a hand-off's `carries` is `payload`, or says nothing either way.
fn carries_match(h: &Node, payload: Option<&str>) -> bool {
    match (carries_of(h), payload) {
        (Some(c), Some(p)) => c == p,
        _ => true,
    }
}

/// How a hand-off is made, as written: the sender `push`es it, the receiver
/// `pull`s it or asks for it (`query`), or it is read where it lies
/// (`in-place`). Left out, the engines decide, and it moves.
pub(crate) fn moves_between_pools(h: &Node) -> bool {
    match text(h, "how").as_deref() {
        Some("in-place") => false,
        Some("push" | "pull" | "query") | None => true,
        Some(_) => true,
    }
}

/// What happens when a hand-off does not arrive: the request `fail`s (the
/// default), or the receiver does the producer's work again (`recompute`).
pub fn recomputes_on_failure(h: &Node) -> bool {
    match text(h, "on-failure").as_deref() {
        Some("recompute") => true,
        Some("fail") | None => false,
        Some(_) => false,
    }
}

// ---------------------------------------------------------------------------
// Cadence.

fn position(order: &[String], word: &str) -> Option<usize> {
    order.iter().position(|w| w == word)
}

/// The coarser of two cadences, in the schema's order. A cadence left out is
/// once a `request`. `None` when either word is not a cadence.
pub fn coarser(order: &[String], a: Option<&str>, b: Option<&str>) -> Option<String> {
    let a = a.unwrap_or("request");
    let b = b.unwrap_or("request");
    let (i, j) = (position(order, a)?, position(order, b)?);
    Some(if i <= j { a } else { b }.to_string())
}

/// Whether an edge at `cadence` may join two pools (docs/102 §4.3), as the
/// `cadences:` rows of `spec/serving-fit.yaml` decide:
///
/// - at or coarser than `request`, yes: an ordinary hop the route walker
///   carries;
/// - finer than `request` and no finer than `chunk`, yes: a phase of one
///   request, or one piece of a streamed request crossing as a stream edge;
/// - finer than `chunk` (`round`, `step`, `layer`), no: that happens inside
///   one unit.
///
/// `None` when the word is not a cadence the schema lists.
pub fn crosses_pools(order: &[String], cadence: &str) -> Option<bool> {
    let at = position(order, cadence)?;
    let request = position(order, "request")?;
    let chunk = position(order, "chunk")?;
    if at <= request {
        return Some(true);
    }
    Some(at <= chunk)
}

// ---------------------------------------------------------------------------
// Keeps.

/// Where a tier of kept state lies, against the pool that reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reach {
    /// Inside the reading pool's unit.
    Unit,
    /// On the reading pool's own machines.
    Machine,
    /// Somewhere else: another pool, a shared store, the whole cluster.
    Beyond,
}

/// How far one tier reaches.
pub(crate) fn tier_reach(tier: &Node) -> Reach {
    if tier.get("store").is_some() {
        return Reach::Beyond;
    }
    let medium = match text(tier, "medium").as_deref() {
        Some("device") | None => Reach::Unit,
        Some("host" | "cxl" | "nvme") => Reach::Machine,
        Some("object" | "remote-pool") => Reach::Beyond,
        Some(_) => Reach::Unit,
    };
    let scope = match text(tier, "scope").as_deref() {
        Some("unit") | None => Reach::Unit,
        Some("node") => Reach::Machine,
        Some(_) => Reach::Beyond,
    };
    medium.max(scope)
}

/// The tiers of a keep, `(name, tier)`.
pub(crate) fn tiers(keep: &Node) -> Vec<(&String, &Node)> {
    map_of(keep, "tiers")
        .map(|m| m.iter().map(|(k, e)| (k, &e.node)).collect())
        .unwrap_or_default()
}

/// How far the widest tier of a keep reaches.
pub(crate) fn keep_reach(keep: &Node) -> Reach {
    tiers(keep)
        .into_iter()
        .map(|(_, t)| tier_reach(t))
        .max()
        .unwrap_or(Reach::Unit)
}

fn keep<'a>(d: &'a Node, name: &str) -> Option<&'a Node> {
    map_of(d, "keeps")?.get(name).map(|e| &e.node)
}

fn stronger(a: Strength, b: Strength) -> Strength {
    if a == Strength::Does || b == Strength::Does {
        Strength::Does
    } else {
        Strength::May
    }
}

fn add_reader(out: &mut Vec<(String, Strength)>, name: &str, strength: Strength) {
    if let Some(found) = out.iter_mut().find(|(n, _)| n == name) {
        found.1 = stronger(found.1, strength);
    } else {
        out.push((name.to_string(), strength));
    }
}

/// The pools that read the keep `name`, each with whether it does now or only
/// may (see the module's own notes for the order of the answer).
pub fn readers_of(cat: &Catalogue, deployment: &Merged, name: &str) -> Vec<(String, Strength)> {
    let d = &deployment.node;
    let mut out = Vec::new();
    let Some(k) = keep(d, name) else {
        return out;
    };
    let home = text(k, "home");
    if let Some(home) = &home {
        add_reader(&mut out, home, Strength::Does);
    }
    let choosers: Vec<&Node> = d
        .get("route")
        .and_then(|r| r.get("chooses-by"))
        .and_then(Node::as_list)
        .map(|cs| {
            cs.iter()
                .filter(|c| text(c, "keeps").as_deref() == Some(name))
                .collect()
        })
        .unwrap_or_default();
    let first = starts(d);
    for c in &choosers {
        if let Some(at) = text(c, "at") {
            add_reader(&mut out, &at, Strength::Does);
            continue;
        }
        for (p, node) in pools(d) {
            if runs(node).iter().any(|w| first.contains(w)) {
                add_reader(&mut out, p, Strength::Does);
            } else if can_run(node).iter().any(|w| first.contains(w)) {
                add_reader(&mut out, p, Strength::May);
            }
        }
    }
    if choosers.is_empty() && home.is_none() {
        let Some(kind) = text(k, "kind") else {
            return out;
        };
        for (p, node) in pools(d) {
            let Some(engine) = engine_of(node) else {
                continue;
            };
            if matches!(lookup(cat, &engine, "keeps", &kind), Lookup::Listed(_)) {
                let strength = if runs(node).is_empty() {
                    Strength::May
                } else {
                    Strength::Does
                };
                add_reader(&mut out, p, strength);
            }
        }
    }
    out
}

fn push_both(out: &mut Vec<Edge>, strength: Strength, mut edge: Edge) {
    edge.strength = Strength::May;
    if strength == Strength::Does {
        out.push(edge.clone());
        edge.strength = Strength::Does;
    }
    out.push(edge);
}

// ---------------------------------------------------------------------------
// The edges.

/// Every edge the deployment needs: cut, then keep, then unit, each at both
/// strengths.
pub fn derive(cat: &Catalogue, deployment: &Merged) -> Vec<Edge> {
    let d = &deployment.node;
    let order = cadence_order(cat.schema);
    let mut out = Vec::new();

    // Cut: a route step whose two works run on two pools.
    let all = pools(d);
    for (a, b, step) in steps(d) {
        let (ca, cb) = (hands_on_every(d, &a), hands_on_every(d, &b));
        let cadence = coarser(&order, Some(&ca), Some(&cb)).or(Some(ca));
        let payload = text(step, "carries");
        for (p, pn) in &all {
            for (q, qn) in &all {
                if p == q {
                    continue;
                }
                let may = can_run(pn).contains(&a) && can_run(qn).contains(&b);
                let does = runs(pn).contains(&a) && runs(qn).contains(&b);
                let edge = |strength| Edge {
                    family: Family::Cut,
                    strength,
                    from: (*p).clone(),
                    to: (*q).clone(),
                    payload: payload.clone(),
                    cadence: cadence.clone(),
                    at: step.span.clone(),
                    members: None,
                };
                if may {
                    out.push(edge(Strength::May));
                }
                if does {
                    out.push(edge(Strength::Does));
                }
            }
        }
    }

    // Keep: kept state read beyond the reader's unit, or held by another pool.
    if let Some(keeps) = map_of(d, "keeps") {
        for (name, entry) in keeps {
            let k = &entry.node;
            let wide = keep_reach(k) > Reach::Unit;
            let home = text(k, "home");
            for (reader, strength) in readers_of(cat, deployment, name) {
                let elsewhere = home.as_deref().is_some_and(|h| h != reader);
                if !wide && !elsewhere {
                    continue;
                }
                push_both(
                    &mut out,
                    strength,
                    Edge {
                        family: Family::Keep,
                        strength,
                        from: name.clone(),
                        to: reader,
                        payload: text(k, "kind"),
                        cadence: None,
                        at: entry.key_span.clone(),
                        members: None,
                    },
                );
            }
        }
    }

    // Unit: an axis whose engine token names the exchange it needs, in the
    // unit's own layout or a member's.
    for (p, pn) in &all {
        let Some(engine) = engine_of(pn) else {
            continue;
        };
        let unit = pn.get("unit");
        let mut layouts: Vec<&Map> = unit.and_then(|u| map_of(u, "parallel")).into_iter().collect();
        for (_, member) in members_of(pn) {
            layouts.extend(map_of(member, "parallel"));
        }
        let mut seen: Vec<&String> = Vec::new();
        for parallel in layouts {
            for (axis, entry) in parallel {
                let more_than_one = matches!(entry.node.value, pact_doc::Value::Int(n) if n > 1);
                if !more_than_one || seen.contains(&axis) || collective(cat, &engine, axis).is_none() {
                    continue;
                }
                seen.push(axis);
                push_both(
                    &mut out,
                    Strength::Does,
                    Edge {
                        family: Family::Unit,
                        strength: Strength::Does,
                        from: (*p).clone(),
                        to: (*p).clone(),
                        payload: Some(axis.clone()),
                        cadence: None,
                        at: entry.key_span.clone(),
                        members: None,
                    },
                );
            }
        }
        member_edges(cat, d, p, pn, &engine, &mut out);
    }
    out
}

/// The members of a pool's unit, `(name, member)`, in the order written.
fn members_of(pool: &Node) -> Vec<(&String, &Node)> {
    pool.get("unit")
        .and_then(|u| map_of(u, "members"))
        .map(|m| m.iter().map(|(k, e)| (k, &e.node)).collect())
        .unwrap_or_default()
}

/// How often a member of `engine`'s kind `member` passes work on, as its
/// `unit-members` token says, with the token's source.
pub fn member_cadence(cat: &Catalogue, engine: &str, member: &str) -> Option<(String, String)> {
    let Lookup::Listed(token) = lookup(cat, engine, "unit-members", member) else {
        return None;
    };
    let cadence = text(token.node, "cadence")?;
    let source = text(token.node, "source").unwrap_or_else(|| "unknown".to_string());
    Some((cadence, source))
}

/// Between members of one unit: each member passes work to every other one,
/// at the sending member's cadence, carrying what a route step from a work
/// it runs to a work the other runs `carries:`.
fn member_edges(cat: &Catalogue, d: &Node, pool: &str, pn: &Node, engine: &str, out: &mut Vec<Edge>) {
    let members = members_of(pn);
    let map = pn.get("unit").and_then(|u| map_of(u, "members"));
    let route = steps(d);
    for (a, an) in &members {
        let cadence = member_cadence(cat, engine, a).map(|(c, _)| c);
        let at = map
            .and_then(|m| m.get(a.as_str()))
            .map_or_else(|| an.span.clone(), |e| e.key_span.clone());
        let theirs = words(an.get("runs"));
        for (b, bn) in &members {
            if a == b {
                continue;
            }
            let ours = words(bn.get("runs"));
            let payload = route
                .iter()
                .find(|(x, y, _)| theirs.contains(x) && ours.contains(y))
                .and_then(|(_, _, s)| text(s, "carries"));
            push_both(
                out,
                Strength::Does,
                Edge {
                    family: Family::Unit,
                    strength: Strength::Does,
                    from: pool.to_string(),
                    to: pool.to_string(),
                    payload,
                    cadence: cadence.clone(),
                    at: at.clone(),
                    members: Some(((*a).clone(), (*b).clone())),
                },
            );
        }
    }
}

/// The does-edges among `edges`.
pub fn does(edges: &[Edge]) -> impl Iterator<Item = &Edge> {
    edges.iter().filter(|e| e.strength == Strength::Does)
}

/// The may-edges among `edges` (every does-edge is also one).
pub fn may(edges: &[Edge]) -> impl Iterator<Item = &Edge> {
    edges.iter().filter(|e| e.strength == Strength::May)
}

/// The exchange an axis token says it needs, with the token's source.
fn collective(cat: &Catalogue, engine: &str, axis: &str) -> Option<(String, String)> {
    let Lookup::Listed(token) = lookup(cat, engine, "parallel-axes", axis) else {
        return None;
    };
    let shape = text(token.node, "collective")?;
    let source = text(token.node, "source").unwrap_or_else(|| "unknown".to_string());
    Some((shape, source))
}

/// Whether an edge needs a completion at all: not when either end is a pool
/// the deployment does not run (`outside: yes`).
pub fn needs_completion(deployment: &Merged, edge: &Edge) -> bool {
    let d = &deployment.node;
    ![&edge.from, &edge.to]
        .iter()
        .any(|end| pool(d, end).is_some_and(is_outside))
}

/// What completes `edge`, if anything.
pub fn completion(cat: &Catalogue, deployment: &Merged, edge: &Edge) -> Option<Completion> {
    let d = &deployment.node;
    let written = hand_offs(d);
    let payload = edge.payload.as_deref();
    match edge.family {
        Family::Cut => written.iter().find_map(|(name, h)| {
            (text(h, "from").as_deref() == Some(edge.from.as_str())
                && text(h, "to").as_deref() == Some(edge.to.as_str())
                && carries_match(h, payload)
                && moves_between_pools(h))
            .then(|| Completion::Written((*name).clone()))
        }),
        Family::Keep => {
            let k = keep(d, &edge.from)?;
            let home = text(k, "home");
            let found = written.iter().find_map(|(name, h)| {
                let from = text(h, "from");
                let from_ok = from.as_deref() == Some(edge.from.as_str())
                    || (from.is_some() && from == home && home.as_deref() != Some(edge.to.as_str()));
                (from_ok
                    && text(h, "to").as_deref() == Some(edge.to.as_str())
                    && carries_match(h, payload))
                .then(|| Completion::Written((*name).clone()))
            });
            found.or_else(|| in_place(cat, d, k, edge))
        }
        Family::Unit if edge.members.is_some() => {
            let (from, _) = edge.members.as_ref()?;
            written
                .iter()
                .find_map(|(name, h)| {
                    let within = text(h, "within").as_deref() == Some(edge.from.as_str());
                    let what = text(h, "carries");
                    let carries_ok = what.is_none() || payload.is_none() || what.as_deref() == payload;
                    (within && carries_ok).then(|| Completion::Written((*name).clone()))
                })
                .or_else(|| {
                    // The unit holds both ends: what passes between its
                    // members never leaves it. A member the engine does not
                    // list is refused for that, once, by the resolved
                    // deployment's checks.
                    let engine = pool(d, &edge.from).and_then(engine_of).unwrap_or_default();
                    Some(Completion::RecordDefault(match member_cadence(cat, &engine, from) {
                        Some((cadence, source)) => format!(
                            "unit-members.{from}.cadence: {cadence} in engines/{engine} (source: {source}), inside one unit"
                        ),
                        None => format!("inside the unit of '{}': its members pass work to each other there", edge.from),
                    }))
                })
        }
        Family::Unit => written
            .iter()
            .find_map(|(name, h)| {
                let within = text(h, "within").as_deref() == Some(edge.from.as_str());
                let what = text(h, "carries");
                let engine = pool(d, &edge.from).and_then(engine_of);
                let shape = engine
                    .as_deref()
                    .and_then(|e| collective(cat, e, payload.unwrap_or_default()))
                    .map(|(s, _)| s);
                let carries_ok = what.is_none() || what.as_deref() == payload || what == shape;
                (within && carries_ok).then(|| Completion::Written((*name).clone()))
            })
            .or_else(|| {
                let engine = pool(d, &edge.from).and_then(engine_of)?;
                let axis = payload?;
                let (shape, source) = collective(cat, &engine, axis)?;
                Some(Completion::RecordDefault(format!(
                    "parallel-axes.{axis}.collective: {shape} in engines/{engine} (source: {source})"
                )))
            }),
    }
}

/// The keep token's `in-place: yes`, for a keep its reader reads where it
/// lies: no home elsewhere, and nothing kept beyond the reader's machine.
fn in_place(cat: &Catalogue, d: &Node, k: &Node, edge: &Edge) -> Option<Completion> {
    if text(k, "home").is_some_and(|h| h != edge.to) || keep_reach(k) > Reach::Machine {
        return None;
    }
    let engine = pool(d, &edge.to).and_then(engine_of)?;
    let kind = text(k, "kind")?;
    let Lookup::Listed(token) = lookup(cat, &engine, "keeps", &kind) else {
        return None;
    };
    (text(token.node, "in-place").as_deref() == Some("yes")).then(|| {
        let source = text(token.node, "source").unwrap_or_else(|| "unknown".to_string());
        Completion::RecordDefault(format!(
            "keeps.{kind}.in-place: yes in engines/{engine} (source: {source})"
        ))
    })
}

// ---------------------------------------------------------------------------
// Engine-internal loops.

/// The works `from` reaches along the route's steps, itself included.
fn reach(d: &Node, from: &str) -> Vec<String> {
    let all = steps(d);
    let mut seen = vec![from.to_string()];
    let mut i = 0;
    while i < seen.len() {
        let at = seen[i].clone();
        for (a, b, _) in &all {
            if *a == at && !seen.contains(b) {
                seen.push(b.clone());
            }
        }
        i += 1;
    }
    seen
}

/// Whether the route walker walks the step `from → to`. Not when the step
/// lies on a loop of the route whose works are all run by the same pools and
/// all hand on finer than `request`: that loop is the engine's own
/// (docs/102 §4.2, a draft–verify loop on one pool).
pub fn walked(cat: &Catalogue, deployment: &Merged, from: &str, to: &str) -> bool {
    let d = &deployment.node;
    let order = cadence_order(cat.schema);
    let Some(request) = position(&order, "request") else {
        return true;
    };
    // The loop: every work `to` reaches that reaches `from` back.
    let round: Vec<String> = reach(d, to)
        .into_iter()
        .filter(|w| reach(d, w).iter().any(|x| x == from))
        .collect();
    if !round.iter().any(|w| w == from) {
        return true;
    }
    let fine = round
        .iter()
        .all(|w| position(&order, &hands_on_every(d, w)).is_some_and(|i| i > request));
    let ran_by = |w: &String| -> Vec<String> {
        pools(d)
            .into_iter()
            .filter(|(_, p)| runs(p).contains(w))
            .map(|(n, _)| n.clone())
            .collect()
    };
    let first = ran_by(&round[0]);
    let one_pool = !first.is_empty() && round.iter().all(|w| ran_by(w) == first);
    !(fine && one_pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = include_str!("../../../../spec/schema.yaml");
    const FIT: &str = include_str!("../../../../spec/serving-fit.yaml");

    fn spec() -> pact_schema::Schema {
        let mut d = pact_diag::Diagnostics::new();
        let s = pact_schema::from_doc::schema_from_yaml(SPEC, &mut d);
        assert!(!d.has_errors(), "the shipped specification loads");
        s
    }

    fn resolved(text: &str) -> Merged {
        Merged {
            name: "d".into(),
            node: pact_doc::parse_yaml(text, camino::Utf8Path::new("deployment.yaml")).unwrap(),
            origin: Default::default(),
            is_fixture: false,
        }
    }

    fn catalogue(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("catalog.yaml")).unwrap()
    }

    #[test]
    fn a_route_step_across_two_pools_is_a_cut_edge() {
        let r = resolved(
            "work:\n  a: {kind: read-input, hands-on-every: request}\n  b: {kind: write-output, hands-on-every: step}\npools:\n  p: {engine: e, runs: [a]}\n  q: {engine: e, runs: [b]}\nroute:\n  starts-at: a\n  then: [{from: a, to: b, carries: kv}]\nhand-offs:\n  kv: {from: p, to: q}\n",
        );
        let root = Node::null(Span::whole_file("catalog.yaml"));
        let schema = spec();
        let cat = Catalogue::new(&root, &schema);
        let edges = derive(&cat, &r);
        let done: Vec<&Edge> = does(&edges).collect();
        assert_eq!(done.len(), 1);
        assert_eq!(may(&edges).count(), 1, "a does-edge is also a may-edge");
        assert_eq!((done[0].from.as_str(), done[0].to.as_str()), ("p", "q"));
        assert_eq!(done[0].payload.as_deref(), Some("kv"));
        assert_eq!(
            done[0].cadence.as_deref(),
            Some("request"),
            "the coarser end"
        );
        assert_eq!(
            completion(&cat, &r, done[0]),
            Some(Completion::Written("kv".into()))
        );
    }

    #[test]
    fn what_a_pool_can_run_makes_an_edge_before_it_runs_it() {
        let r = resolved(
            "work:\n  a: {kind: x}\n  b: {kind: y}\npools:\n  p: {engine: e, can-run: [a, b], runs: [a]}\n  q: {engine: e, can-run: [a, b], runs: [b]}\nroute:\n  starts-at: a\n  then: [{from: a, to: b}]\n",
        );
        let root = Node::null(Span::whole_file("catalog.yaml"));
        let schema = spec();
        let cat = Catalogue::new(&root, &schema);
        let edges = derive(&cat, &r);
        let pairs: Vec<(&str, &str, Strength)> = edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str(), e.strength))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("p", "q", Strength::May),
                ("p", "q", Strength::Does),
                ("q", "p", Strength::May)
            ]
        );
    }

    #[test]
    fn a_keep_beyond_the_unit_is_an_edge_to_the_pool_that_reads_it() {
        let r = resolved(
            "work:\n  a: {kind: x}\n  b: {kind: y}\npools:\n  p: {engine: e, runs: [a]}\n  q: {engine: e, runs: [b]}\nkeeps:\n  c:\n    kind: kv\n    tiers:\n      d: {medium: device, scope: unit}\n      r: {medium: remote-pool, scope: cluster}\nhand-offs:\n  reload: {from: c, to: p, carries: kv}\nroute:\n  starts-at: a\n  then: [{from: a, to: b}]\n  chooses-by: [{scorer: s, keeps: c}]\n",
        );
        let root = catalogue("engines:\n  e:\n    keeps:\n      kv: {source: s, in-place: yes}\n");
        let schema = spec();
        let cat = Catalogue::new(&root, &schema);
        let keep_edges: Vec<Edge> = derive(&cat, &r)
            .into_iter()
            .filter(|e| e.family == Family::Keep && e.strength == Strength::Does)
            .collect();
        assert_eq!(
            keep_edges.len(),
            1,
            "read by the pool the request starts on"
        );
        assert_eq!(keep_edges[0].to, "p");
        assert_eq!(
            completion(&cat, &r, &keep_edges[0]),
            Some(Completion::Written("reload".into()))
        );
        // The same keep on the machine alone is read in place.
        let local = resolved(
            "work:\n  a: {kind: x}\npools:\n  p: {engine: e, runs: [a]}\nkeeps:\n  c:\n    kind: kv\n    tiers:\n      h: {medium: host, scope: node}\nroute:\n  starts-at: a\n",
        );
        let edges = derive(&cat, &local);
        let e = does(&edges)
            .next()
            .expect("a host tier reaches past the unit");
        assert!(matches!(
            completion(&cat, &local, e),
            Some(Completion::RecordDefault(_))
        ));
    }

    #[test]
    fn an_axis_with_a_collective_is_a_unit_edge_the_record_completes() {
        let r = resolved(
            "work:\n  a: {kind: x}\npools:\n  p: {engine: e, runs: [a], unit: {parallel: {tp: 2, pp: 1}}}\nroute:\n  starts-at: a\n",
        );
        let root = catalogue(
            "engines:\n  e:\n    parallel-axes:\n      tp: {source: the manual, collective: all-reduce}\n      pp: {source: the manual, collective: send-receive}\n",
        );
        let schema = spec();
        let cat = Catalogue::new(&root, &schema);
        let edges = derive(&cat, &r);
        let unit: Vec<&Edge> = does(&edges).filter(|e| e.family == Family::Unit).collect();
        assert_eq!(unit.len(), 1, "pp: 1 exchanges nothing");
        assert!(matches!(
            completion(&cat, &r, unit[0]),
            Some(Completion::RecordDefault(s)) if s.contains("all-reduce")
        ));
    }

    #[test]
    fn a_draft_verify_loop_on_one_pool_is_not_walked() {
        let one = resolved(
            "work:\n  draft: {kind: x, hands-on-every: step}\n  verify: {kind: y, hands-on-every: step}\n  after: {kind: z}\npools:\n  w: {engine: e, runs: [draft, verify]}\n  o: {engine: e, runs: [after]}\nroute:\n  starts-at: verify\n  then: [{from: verify, to: draft}, {from: draft, to: verify}, {from: verify, to: after}]\n",
        );
        let root = Node::null(Span::whole_file("catalog.yaml"));
        let schema = spec();
        let cat = Catalogue::new(&root, &schema);
        assert!(!walked(&cat, &one, "verify", "draft"));
        assert!(!walked(&cat, &one, "draft", "verify"));
        assert!(walked(&cat, &one, "verify", "after"), "not on the loop");
        let two = resolved(
            "work:\n  draft: {kind: x, hands-on-every: step}\n  verify: {kind: y, hands-on-every: step}\npools:\n  w: {engine: e, runs: [verify]}\n  v: {engine: e, runs: [draft]}\nroute:\n  starts-at: verify\n  then: [{from: verify, to: draft}, {from: draft, to: verify}]\n",
        );
        assert!(walked(&cat, &two, "verify", "draft"), "two pools: walked");
    }

    /// The code decides every row of `cadences:` in `spec/serving-fit.yaml`
    /// as the row does: the edge happens at the coarser of its ends, and
    /// crosses pools as the row says.
    #[test]
    fn the_cadence_rows_are_what_the_code_decides() {
        let order = cadence_order(&spec());
        assert_eq!(order.first().map(String::as_str), Some("session"));
        let fit =
            pact_doc::parse_yaml(FIT, camino::Utf8Path::new("spec/serving-fit.yaml")).unwrap();
        let rows = fit
            .get("cadences")
            .and_then(Node::as_list)
            .expect("a cadences: section");
        assert!(
            rows.len() >= order.len(),
            "a row for every cadence at least"
        );
        let mut every_word = Vec::new();
        for row in rows {
            let from = text(row, "from").expect("from");
            let to = text(row, "to").expect("to");
            let crosses = text(row, "crosses").expect("crosses") == "yes";
            assert!(text(row, "because").is_some(), "{from} → {to} says why");
            let at = coarser(&order, Some(&from), Some(&to)).expect("both are cadences");
            assert_eq!(
                crosses_pools(&order, &at),
                Some(crosses),
                "{from} → {to}: the row says crosses: {crosses}"
            );
            if from == to {
                every_word.push(from);
            }
        }
        for word in &order {
            assert!(every_word.contains(word), "a row holds {word} on both ends");
        }
    }

    #[test]
    fn the_closed_words_are_read_as_written() {
        let h = |s: &str| pact_doc::parse_yaml(s, camino::Utf8Path::new("h.yaml")).unwrap();
        assert!(!moves_between_pools(&h("how: in-place\n")));
        assert!(moves_between_pools(&h("how: pull\n")));
        assert!(recomputes_on_failure(&h("on-failure: recompute\n")));
        assert!(!recomputes_on_failure(&h("on-failure: fail\n")));
        assert_eq!(tier_reach(&h("medium: remote-pool\n")), Reach::Beyond);
        assert_eq!(
            tier_reach(&h("medium: host\nscope: node\n")),
            Reach::Machine
        );
        assert_eq!(tier_reach(&h("medium: device\nscope: unit\n")), Reach::Unit);
        assert_eq!(tier_reach(&h("medium: device\nstore: s\n")), Reach::Beyond);
    }
}
