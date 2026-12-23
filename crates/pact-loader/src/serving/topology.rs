//! **Topology** of the serving extension (docs/101 §4.2–§4.5,
//! §6.3, §8.1; docs/102 §4.2–§4.4, §6.2, §6.6).
//!
//! Which pool runs which work, the hand-offs the route and the kept state
//! need and what carries each, how kept state is kept apart, and writes to
//! topology while serving. The edges themselves come from [`super::edges`],
//! whose notes say how each family is derived, what completes an edge, and
//! how a pool written `outside: yes` is treated (its edges need no
//! completion: the deployment does not run it).
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/work-nobody-runs` | a work the route reaches is in no pool's `runs` |
//! | `serving/a-pool-runs-what-it-cannot` | a pool `runs` a work that is not in its `can-run` |
//! | `serving/a-hand-off-nobody-carries` | a route step that does cross two pools has no hand-off that carries it |
//! | `serving/a-derived-edge-with-no-completion` | an edge that only may happen (`can-run`), a keep edge or a unit edge has no completion; or a hand-off names a `protocol:` its engines list no `hand-off-protocol` entry for, and they have no stage contract |
//! | `serving/a-protocol-entry-that-does-not-read` | the two ends of a hand-off, on two engines, both list the `hand-off-protocol` entry that carries it (the one it writes, or, when it writes none, any both list for its payload), with another `dispatch` or other moves |
//! | `serving/engine-state-with-no-protocol` | a hand-off carries an engine's own working state, writes no `protocol:`, and its engines' records resolve none either |
//! | `serving/a-cache-carrying-the-wrong-thing` | a hand-off to or from a keep carries something other than the keep's `kind`; or no engine that reads a keep lists its kind, where the keep has no home, scorer `at:` or hand-off naming its readers (those are held by the records rules' `serving/an-engine-that-cannot`, one mistake, one message) |
//! | `serving/pools-joined-below-request-cadence` | a route step between two pools whose works both hand on finer than a `chunk`, or a hand-off between two pools written `every:` that often |
//! | `serving/a-hand-off-nothing-needs` (warning) | a written hand-off joins ends no derived edge joins |
//! | `serving/a-cache-shared-across-tenants` (warning) | `kept-apart-by: nothing` with no `because:` |
//! | `serving/a-keep-shared-across-fingerprints` | a keep read beyond one unit, or shared, whose written `valid-while` leaves out `fingerprint` |
//! | `serving/engine-state-across-models` | a hand-off between two pools carries a payload an end's engine marks `engine-state: yes`, and the two pools do not load the same models |
//! | `serving/a-hand-off-with-two-shapes` | a hand-off writes both `within:` and `from:`/`to:` |
//! | `serving/a-live-write-to-topology` | a change `writes` under `runs`, `can-run`, `work`, `models` or `unit.members`, or a place that holds one (`pools`, `pools.<p>`, `pools.<p>.unit`) |
//! | `serving/a-name-for-nothing` | a change `writes` a path that is not dotted names, that is no place of a deployment, that names a pool the deployment lacks, or a setting the pool's engine does not list |
//! | `serving/bound-at-wider-than-the-engine` | a change `writes` a setting the pool's engine binds at `start` (or says nothing about) |
//! | `serving/a-name-for-nothing` | a tier's `store:` names no `records/stores/` entry; a hand-off's `link-class:` names none of the cluster's |
//!
//! **Two rules about connectors, and the difference.**
//! `serving/engine-state-with-no-protocol` is about a hand-off that never says
//! how to move an engine's own state: no `protocol:` is written, and the
//! records cannot fill one in (no `hand-off-protocol` entry for the payload
//! that every engine at its ends lists, and no stage contract on all of them).
//! `serving/a-derived-edge-with-no-completion` is about a hand-off that names
//! a way of moving it the records do not know: a `protocol:` is written, and
//! the engines at its ends list neither a `hand-off-protocol` entry for
//! `<payload>/<connector>` nor a stage contract. One mistake draws one of the
//! two, never both.
//!
//! One mistake, one message: a route step refused for its cadence draws no
//! completion refusal (the fix is to put both works on one pool, after which
//! no hand-off is needed), a step that does cross pools draws no second
//! refusal as a may-edge, and a name the schema already refused is not read.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};

use super::capability::{Key, Lookup, available, found_under, lookup};
use super::edges::{
    self, Edge, Family, Reach, Strength, carries_of, hand_offs, hands_on_every, keep_reach, steps,
};
use super::{Catalogue, Merged, cadence_order, text_of, words};

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn map_of<'a>(node: &'a Node, key: &str) -> Option<&'a Map> {
    node.get(key).and_then(Node::as_map)
}

fn key_span(map: Option<&Map>, key: &str) -> Option<Span> {
    map?.get(key).map(|e| e.key_span.clone())
}

fn field_span(node: &Node, key: &str) -> Span {
    key_span(node.as_map(), key).unwrap_or_else(|| node.span.clone())
}

fn pool<'a>(d: &'a Node, name: &str) -> Option<&'a Node> {
    map_of(d, "pools")?.get(name).map(|e| &e.node)
}

fn keep<'a>(d: &'a Node, name: &str) -> Option<&'a Node> {
    map_of(d, "keeps")?.get(name).map(|e| &e.node)
}

fn engine(d: &Node, pool_name: &str) -> Option<String> {
    pool(d, pool_name).and_then(|p| text(p, "engine"))
}

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    let mut out = Vec::new();
    for r in resolved {
        assignment(r, &mut out);
        let order = cadence_order(cat.schema);
        let all = edges::derive(cat, r);
        let too_fine = cadence(r, &order, &all, &mut out);
        completions(cat, r, &all, &too_fine, &mut out);
        protocols(cat, r, &mut out);
        state_across_models(cat, r, &mut out);
        caches(cat, r, &mut out);
        nothing_needs(r, &all, &mut out);
        tenants_and_fingerprints(r, &mut out);
        names(cat, r, &mut out);
        live_writes(cat, &r.node, true, &mut out);
    }
    if let Some(packages) = cat.all_packages() {
        for versions in packages.values() {
            for v in versions.node.as_map().into_iter().flat_map(|m| m.values()) {
                if let Some(shape) = v.node.get("shape") {
                    live_writes(cat, shape, false, &mut out);
                }
            }
        }
    }
    // A package's lines are merged into every deployment that uses it, so one
    // line can be refused once per deployment: say it once.
    let mut seen = BTreeSet::new();
    for d in out {
        let key = (
            d.rule,
            d.span.file.to_string(),
            d.span.byte_start,
            d.span.byte_end,
            d.message.clone(),
        );
        if seen.insert(key) {
            diags.push(d);
        }
    }
}

// ---------------------------------------------------------------------------
// Rules 1 and 2: assignment.

fn assignment(r: &Merged, out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    let Some(pools) = map_of(d, "pools") else {
        return;
    };
    // 2. runs ⊄ can-run.
    for (name, entry) in pools {
        let p = &entry.node;
        if p.get("can-run").is_none() {
            continue;
        }
        let able = words(p.get("can-run"));
        let items: Vec<&Node> = match p.get("runs") {
            Some(n) => n
                .as_list()
                .map(|l| l.iter().collect())
                .unwrap_or_else(|| vec![n]),
            None => Vec::new(),
        };
        for item in items {
            let Some(w) = text_of(item) else { continue };
            if able.contains(&w) {
                continue;
            }
            out.push(Diagnostic::error(
                "serving/a-pool-runs-what-it-cannot",
                item.span.clone(),
                format!(
                    "The pool '{name}' runs '{w}', and '{w}' is not among what it `can-run`: a \
                     pool is started able to do some work and may only ever be given that work."
                ),
                format!(
                    "Add '{w}' to `can-run:` of '{name}' — `can-run: [{}]` — or take it out of \
                     `runs:`.",
                    able.iter()
                        .cloned()
                        .chain([w.clone()])
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
    }
    // 1. A work the route reaches that no pool runs.
    let Some(work) = map_of(d, "work") else {
        return;
    };
    let mut reached: Vec<String> = edges::starts(d);
    let route = steps(d);
    let mut i = 0;
    while i < reached.len() {
        let at = reached[i].clone();
        for (a, b, _) in &route {
            if *a == at && !reached.contains(b) {
                reached.push(b.clone());
            }
        }
        i += 1;
    }
    for w in &reached {
        let Some(entry) = work.get(w) else { continue };
        let run = pools
            .values()
            .any(|p| words(p.node.get("runs")).contains(w));
        if run {
            continue;
        }
        out.push(Diagnostic::error(
            "serving/work-nobody-runs",
            entry.key_span.clone(),
            format!(
                "The route reaches '{w}', and no pool runs it: a request that gets here has \
                 nothing to do the work."
            ),
            format!(
                "Add '{w}' to `runs:` and `can-run:` of the pool that should do it — `runs: \
                 [{w}]` — or take it off the route."
            ),
        ));
    }
}

// ---------------------------------------------------------------------------
// Rule 7: cadence across pools.

/// Refuses route steps and hand-offs that join two pools more often than a
/// pool boundary may be crossed. Returns the cut edges refused, as
/// `(from, to, step)`, so the completion rules do not refuse them again.
fn cadence(
    r: &Merged,
    order: &[String],
    all: &[Edge],
    out: &mut Vec<Diagnostic>,
) -> Vec<(String, String, Span)> {
    let d = &r.node;
    let mut refused: Vec<(String, String, Span)> = Vec::new();
    for e in all.iter().filter(|e| e.family == Family::Cut) {
        let Some(at) = e.cadence.as_deref() else {
            continue;
        };
        if edges::crosses_pools(order, at) != Some(false) {
            continue;
        }
        let key = (e.from.clone(), e.to.clone(), e.at.clone());
        if refused.contains(&key) {
            continue;
        }
        refused.push(key);
        let (a, b) = step_works(d, &e.at).unwrap_or_default();
        let (ca, cb) = (hands_on_every(d, &a), hands_on_every(d, &b));
        let may = if e.strength == Strength::May
            && !all.iter().any(|x| {
                x.strength == Strength::Does && x.from == e.from && x.to == e.to && x.at == e.at
            }) {
            " if a change moved the work there"
        } else {
            ""
        };
        out.push(Diagnostic::error(
            "serving/pools-joined-below-request-cadence",
            e.at.clone(),
            format!(
                "'{a}' on '{}' hands on every '{ca}' and '{b}' on '{}' every '{cb}', so this step \
                 would join two pools every '{at}'{may}: something handed on that often happens \
                 inside one unit, never between pools, which are only joined once a `request` \
                 (or once a `chunk`, as a stream).",
                e.from, e.to
            ),
            format!(
                "Run '{a}' and '{b}' on one pool (both in its `runs:` and `can-run:`), or make \
                 them one unit of devices."
            ),
        ));
    }
    for (name, h) in hand_offs(d) {
        let (Some(from), Some(to), Some(every)) =
            (text(h, "from"), text(h, "to"), text(h, "every"))
        else {
            continue;
        };
        if from == to || pool(d, &from).is_none() || pool(d, &to).is_none() {
            continue;
        }
        if edges::crosses_pools(order, &every) != Some(false) {
            continue;
        }
        if refused.iter().any(|(f, t, _)| *f == from && *t == to) {
            continue;
        }
        out.push(Diagnostic::error(
            "serving/pools-joined-below-request-cadence",
            field_span(h, "every"),
            format!(
                "The hand-off '{name}' joins the pools '{from}' and '{to}' every '{every}': \
                 something handed on that often happens inside one unit, never between pools, \
                 which are only joined once a `request` (or once a `chunk`, as a stream)."
            ),
            "Write `every: request` if it happens once a request, or run both ends on one pool \
             so nothing crosses."
                .to_string(),
        ));
    }
    refused
}

/// The two works of the route step at `at`.
fn step_works(d: &Node, at: &Span) -> Option<(String, String)> {
    steps(d)
        .into_iter()
        .find(|(_, _, s)| s.span == *at)
        .map(|(a, b, _)| (a, b))
}

// ---------------------------------------------------------------------------
// Rules 3 and 4: completions.

/// What a suggested hand-off travels over: the cluster's first way, or a gap.
fn over_word(cat: &Catalogue, d: &Node) -> String {
    text(d, "cluster")
        .and_then(|c| cat.cluster(&c))
        .and_then(|c| words(c.get("over")).into_iter().next())
        .unwrap_or_else(|| "…".to_string())
}

fn completions(
    cat: &Catalogue,
    r: &Merged,
    all: &[Edge],
    too_fine: &[(String, String, Span)],
    out: &mut Vec<Diagnostic>,
) {
    let d = &r.node;
    let mut said: Vec<(Family, String, String, Span)> = Vec::new();
    // Does-edges first, so a step that does cross is refused as one, once.
    let ordered = edges::does(all).chain(edges::may(all));
    for e in ordered {
        let key = (e.family, e.from.clone(), e.to.clone(), e.at.clone());
        if said.contains(&key) {
            continue;
        }
        said.push(key);
        if !edges::needs_completion(r, e) || edges::completion(cat, r, e).is_some() {
            continue;
        }
        if too_fine
            .iter()
            .any(|(f, t, s)| *f == e.from && *t == e.to && *s == e.at)
        {
            continue;
        }
        out.push(match (e.family, e.strength) {
            (Family::Cut, Strength::Does) => nobody_carries(cat, d, e),
            (Family::Cut, Strength::May) => may_edge(cat, d, e),
            (Family::Keep, _) => keep_edge(d, e),
            (Family::Unit, _) => unit_edge(e),
        });
    }
}

/// A word about a hand-off already written between the edge's ends that does
/// not carry it.
fn near_miss(d: &Node, e: &Edge) -> String {
    for (name, h) in hand_offs(d) {
        if text(h, "from").as_deref() != Some(e.from.as_str())
            || text(h, "to").as_deref() != Some(e.to.as_str())
        {
            continue;
        }
        if !edges::moves_between_pools(h) {
            return format!(
                " The hand-off '{name}' between them says `how: in-place`, and one pool cannot \
                 read another's memory where it lies."
            );
        }
        if let (Some(c), Some(p)) = (carries_of(h), e.payload.as_deref())
            && c != p
        {
            return format!(" The hand-off '{name}' between them carries '{c}', not '{p}'.");
        }
    }
    String::new()
}

fn suggested(cat: &Catalogue, d: &Node, e: &Edge) -> String {
    let payload = e.payload.clone();
    let name = payload.clone().unwrap_or_else(|| "handed-on".to_string());
    let carries = payload
        .map(|p| format!(", carries: {p}"))
        .unwrap_or_default();
    let every = e.cadence.clone().unwrap_or_else(|| "request".to_string());
    format!(
        "`{name}: {{from: {}, to: {}{carries}, every: {every}, over: [{}], protocol: …}}`",
        e.from,
        e.to,
        over_word(cat, d)
    )
}

fn nobody_carries(cat: &Catalogue, d: &Node, e: &Edge) -> Diagnostic {
    let (a, b) = step_works(d, &e.at).unwrap_or_default();
    let what = e
        .payload
        .as_deref()
        .map(|p| format!("'{p}'"))
        .unwrap_or_else(|| "what it hands on".to_string());
    Diagnostic::error(
        "serving/a-hand-off-nobody-carries",
        e.at.clone(),
        format!(
            "'{b}' runs on '{}' and '{a}' runs on '{}', and nothing carries {what} from one to \
             the other.{}",
            e.to,
            e.from,
            near_miss(d, e)
        ),
        format!(
            "Add a hand-off under `hand-offs:` — {} — naming how it travels and the connector \
             both engines list.",
            suggested(cat, d, e)
        ),
    )
}

fn may_edge(cat: &Catalogue, d: &Node, e: &Edge) -> Diagnostic {
    let (a, b) = step_works(d, &e.at).unwrap_or_default();
    let what = e
        .payload
        .as_deref()
        .map(|p| format!("'{p}'"))
        .unwrap_or_else(|| "what it hands on".to_string());
    Diagnostic::error(
        "serving/a-derived-edge-with-no-completion",
        e.at.clone(),
        format!(
            "'{}' can run '{a}' and '{}' can run '{b}', and the route goes from '{a}' to '{b}': \
             if a change moved the work there, nothing would carry {what} from '{}' to '{}'.{}",
            e.from,
            e.to,
            e.from,
            e.to,
            near_miss(d, e)
        ),
        format!(
            "Add the hand-off now, so the move is checked before it is made — {} — or take \
             '{a}' out of `can-run:` of '{}'.",
            suggested(cat, d, e),
            e.from
        ),
    )
}

fn keep_edge(d: &Node, e: &Edge) -> Diagnostic {
    let k = keep(d, &e.from);
    let kind = e.payload.clone().unwrap_or_else(|| "it".to_string());
    let why = match k.map(keep_reach) {
        Some(Reach::Beyond) => "it is kept beyond the machines of".to_string(),
        Some(Reach::Machine) => "it is kept beyond the unit of".to_string(),
        _ => format!(
            "it is held by '{}', apart from",
            k.and_then(|k| text(k, "home")).unwrap_or_default()
        ),
    };
    // How a request finds its entry says when the reader reads it.
    let found = k
        .and_then(|k| text(k, "found-by"))
        .map(|f| format!(" (a request finds its entry by '{f}')"))
        .unwrap_or_default();
    Diagnostic::error(
        "serving/a-derived-edge-with-no-completion",
        e.at.clone(),
        format!(
            "'{}' keeps '{kind}', {why} '{}', which reads it{found}, and nothing brings it from \
             '{}' to '{}', and the engine does not read it where it lies.",
            e.from, e.to, e.from, e.to
        ),
        format!(
            "Add a hand-off under `hand-offs:` — `reload: {{from: {}, to: {}, carries: {kind}, \
             every: turn}}` — or keep it on the reading pool's own devices.",
            e.from, e.to
        ),
    )
}

fn unit_edge(e: &Edge) -> Diagnostic {
    let axis = e.payload.clone().unwrap_or_default();
    Diagnostic::error(
        "serving/a-derived-edge-with-no-completion",
        e.at.clone(),
        format!(
            "'{}' splits its work by '{axis}' across its devices, and nothing says what they \
             exchange.",
            e.from
        ),
        format!(
            "Add a hand-off `within: {}` that says how it travels, or the `collective:` to the \
             engine's '{axis}' entry under `parallel-axes:` with its source.",
            e.from
        ),
    )
}

// ---------------------------------------------------------------------------
// Rules 4 (the protocol clause) and 5: connectors.

/// The engines at the ends of a hand-off: a pool's own, and a keep's home
/// pool's.
fn end_engines(d: &Node, h: &Node) -> Vec<String> {
    let mut out = Vec::new();
    for end in [text(h, "from"), text(h, "to")].into_iter().flatten() {
        let at = if pool(d, &end).is_some() {
            Some(end)
        } else {
            keep(d, &end).and_then(|k| text(k, "home"))
        };
        if let Some(e) = at.and_then(|p| engine(d, &p))
            && !out.contains(&e)
        {
            out.push(e);
        }
    }
    out
}

/// The cluster a deployment runs on and the site profile it runs under.
fn site_of(cat: &Catalogue, d: &Node) -> Option<(String, String)> {
    let cluster = text(d, "cluster")?;
    let profile = cat.cluster(&cluster).and_then(|c| text(c, "profile"))?;
    Some((cluster, profile))
}

/// The exposures the site profile of a deployment's cluster refuses.
fn refused_exposures(cat: &Catalogue, d: &Node) -> Vec<String> {
    site_of(cat, d)
        .and_then(|(_, profile)| cat.records("profiles", &profile))
        .map(|r| words(r.get("refuses-exposure")))
        .unwrap_or_default()
}

/// An engine's own working state means something only to the model that
/// made it: a hand-off of it between pools that load other models hands over
/// numbers the receiver reads as nonsense. docs/101 §8.2 leaves rules for
/// state shared across models to later; until then the two ends load the
/// same models.
fn state_across_models(cat: &Catalogue, r: &Merged, out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    for (name, h) in hand_offs(d) {
        let (Some(from), Some(to)) = (text(h, "from"), text(h, "to")) else {
            continue;
        };
        let (Some(a), Some(b)) = (pool(d, &from), pool(d, &to)) else {
            continue; // a kept store's end, or a name the schema refused
        };
        let Some(payload) = carries_of(h) else { continue };
        let state = [&from, &to].iter().filter_map(|p| engine(d, p)).any(|e| {
            matches!(lookup(cat, &e, "payloads", &payload), Lookup::Listed(t)
                if t.node.get("engine-state").and_then(text_of).as_deref() == Some("yes"))
        });
        if !state {
            continue;
        }
        let mut ma = words(a.get("models"));
        let mut mb = words(b.get("models"));
        ma.sort();
        mb.sort();
        if ma == mb {
            continue;
        }
        out.push(Diagnostic::error(
            "serving/engine-state-across-models",
            field_span(h, "carries"),
            format!(
                "The hand-off '{name}' carries '{payload}', an engine's own working state, from \
                 '{from}' (which loads {}) to '{to}' (which loads {}). That state means \
                 something only to the model that made it.",
                ma.join(", "),
                mb.join(", ")
            ),
            format!(
                "Load the same models in '{from}' and '{to}', or hand over something that is \
                 not engine state (the request itself), and let '{to}' do the work again."
            ),
        ));
    }
}

fn has_stage_contract(cat: &Catalogue, engine: &str) -> bool {
    found_under(cat, &Key::engine(engine), "stage-contract", "").is_some()
}

/// The `hand-off-protocol` keys an engine lists for `payload`, on its record
/// or an installed plugin (docs/102 §4.5).
fn protocol_keys(cat: &Catalogue, engine: &str, payload: &str) -> Vec<String> {
    let prefix = format!("{payload}/");
    available(cat, &Key::engine(engine), "hand-off-protocol")
        .into_iter()
        .filter(|k| k.starts_with(&prefix))
        .map(str::to_string)
        .collect()
}

/// The two ends of a hand-off list one `hand-off-protocol` key with other
/// moves (another `dispatch`, or other request edits, copy, member facts or
/// failure call): the route walker would make one end's moves on a request
/// the other end's record says is made otherwise. Refused under
/// `serving/a-protocol-entry-that-does-not-read`, naming both records. The
/// keys looked at are the one the hand-off writes, or, when it writes none,
/// every key both ends list for its payload.
fn disagreeing_entries(cat: &Catalogue, d: &Node, name: &str, h: &Node, payload: &str, engines: &[String], out: &mut Vec<Diagnostic>) {
    let [from, to] = engines else {
        return;
    };
    let _ = d;
    let keys: Vec<String> = match text(h, "protocol") {
        Some(written) if written.contains('/') => vec![written],
        Some(written) => vec![format!("{payload}/{written}")],
        None => {
            let theirs = protocol_keys(cat, to, payload);
            protocol_keys(cat, from, payload).into_iter().filter(|k| theirs.contains(k)).collect()
        }
    };
    for key in keys {
        let (Lookup::Listed(a), Lookup::Listed(b)) = (lookup(cat, from, "hand-off-protocol", &key), lookup(cat, to, "hand-off-protocol", &key)) else {
            continue;
        };
        let dispatch = |n: &Node| n.get("dispatch").and_then(text_of).unwrap_or_default();
        let (da, db) = (dispatch(a.node), dispatch(b.node));
        let moves_differ = super::resolved::protocols::moves_of(a.node) != super::resolved::protocols::moves_of(b.node);
        if da == db && !moves_differ {
            continue;
        }
        let differ = if da != db {
            format!("'{from}' dispatches it `{da}` and '{to}' `{db}`")
        } else {
            "their request edits, copy, member facts or failure call differ".to_string()
        };
        out.push(Diagnostic::error(
            "serving/a-protocol-entry-that-does-not-read",
            field_span(h, if text(h, "protocol").is_some() { "protocol" } else { "carries" }),
            format!(
                "The hand-off '{name}' is carried by the `hand-off-protocol` entry '{key}', which engines/{from}.yaml and engines/{to}.yaml both list, and not alike: {differ}. The route walker makes one set of moves for both ends."
            ),
            format!(
                "Make the two entries '{key}' alike — the same `dispatch` and the same moves — in engines/{from}.yaml and engines/{to}.yaml (or the plugins installed into them), or write a `protocol:` both list alike."
            ),
        ));
    }
}

fn protocols(cat: &Catalogue, r: &Merged, out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    for (name, h) in hand_offs(d) {
        let Some(payload) = carries_of(h) else {
            continue;
        };
        let engines = end_engines(d, h);
        // An engine with no record decides nothing.
        if engines.is_empty() || engines.iter().any(|e| cat.engine(e).is_none()) {
            continue;
        }
        disagreeing_entries(cat, d, name, h, &payload, &engines, out);
        let contract = engines.iter().all(|e| has_stage_contract(cat, e));
        let names = engines
            .iter()
            .map(|e| format!("'{e}'"))
            .collect::<Vec<_>>()
            .join(" and ");
        match text(h, "protocol") {
            Some(written) => {
                let key = if written.contains('/') {
                    written.clone()
                } else {
                    format!("{payload}/{written}")
                };
                let listed = engines.iter().all(|e| {
                    matches!(lookup(cat, e, "hand-off-protocol", &key), Lookup::Listed(_))
                });
                if listed || contract {
                    continue;
                }
                let connector = key
                    .split_once('/')
                    .map_or(key.as_str(), |(_, c)| c)
                    .to_string();
                let first = engines.first().cloned().unwrap_or_default();
                out.push(Diagnostic::error(
                    "serving/a-derived-edge-with-no-completion",
                    field_span(h, "protocol"),
                    format!(
                        "The hand-off '{name}' moves '{payload}' with the connector \
                         '{connector}', and the record of {names} lists neither a stage contract \
                         nor a hand-off protocol for '{key}'."
                    ),
                    format!(
                        "Install the engine plugin that implements the stage contract, or add a \
                         `hand-off-protocol: {{{key}: …}}` entry to engines/{first}.yaml with its \
                         source."
                    ),
                ));
            }
            None => {
                let state = engines.iter().any(|e| {
                    matches!(lookup(cat, e, "payloads", &payload), Lookup::Listed(t)
                        if t.node.get("engine-state").and_then(text_of).as_deref() == Some("yes"))
                });
                if !state || contract {
                    continue;
                }
                let mut common = protocol_keys(cat, &engines[0], &payload);
                for e in &engines[1..] {
                    let theirs = protocol_keys(cat, e, &payload);
                    common.retain(|k| theirs.contains(k));
                }
                // The records resolve one: it is in use as if written, so
                // the site's refused exposures hold of it too.
                let refused = refused_exposures(cat, d);
                let allowed: Vec<&String> = common
                    .iter()
                    .filter(|k| {
                        engines.iter().all(|e| match lookup(cat, e, "hand-off-protocol", k) {
                            Lookup::Listed(t) => {
                                !refused.iter().any(|r| r == t.exposure.unwrap_or("stable"))
                            }
                            Lookup::NotListed | Lookup::NoRecord => true,
                        })
                    })
                    .collect();
                if !allowed.is_empty() {
                    continue;
                }
                if !common.is_empty() {
                    let (cluster, profile) = site_of(cat, d).unwrap_or_default();
                    out.push(Diagnostic::error(
                        "serving/a-token-at-an-exposure-this-site-refuses",
                        field_span(h, "carries"),
                        format!(
                            "The hand-off '{name}' writes no `protocol:`, and every way of \
                             handing '{payload}' over that {names} both list — {} — is at an \
                             exposure the site profile '{profile}' of the cluster '{cluster}' \
                             refuses.",
                            common.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(", ")
                        ),
                        format!(
                            "Give the engines' records a `hand-off-protocol` entry for \
                             '{payload}' at an exposure the site allows, or — if the site has \
                             decided to run one of these — take its exposure out of \
                             `refuses-exposure:` in `records/profiles/{profile}`."
                        ),
                    ));
                    continue;
                }
                out.push(Diagnostic::error(
                    "serving/engine-state-with-no-protocol",
                    field_span(h, "carries"),
                    format!(
                        "The hand-off '{name}' carries '{payload}', which is an engine's own \
                         working state, and it names no `protocol:`; nor do the records of \
                         {names} list a `hand-off-protocol` entry for '{payload}' that every end \
                         has, or a stage contract, to move it by."
                    ),
                    format!(
                        "Write `protocol: {payload}/<connector>` naming an entry every engine at \
                         its ends lists under `hand-off-protocol:`, or install the engine plugin \
                         that implements the stage contract."
                    ),
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 6: a cache carrying the wrong thing.

fn caches(cat: &Catalogue, r: &Merged, out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    let Some(keeps) = map_of(d, "keeps") else {
        return;
    };
    for (name, entry) in keeps {
        let k = &entry.node;
        let Some(kind) = text(k, "kind") else {
            continue;
        };
        // The readers `serving/an-engine-that-cannot` already holds the kind
        // against (the records rules: the keep's home, a scorer's `at:`, the other end
        // of a hand-off with it). When there are any, that rule speaks for
        // the kind and this one does not (one mistake, one message).
        let mut named: Vec<String> = text(k, "home").into_iter().collect();
        named.extend(
            d.get("route")
                .and_then(|r| r.get("chooses-by"))
                .and_then(Node::as_list)
                .into_iter()
                .flatten()
                .filter(|c| text(c, "keeps").as_deref() == Some(name.as_str()))
                .filter_map(|c| text(c, "at")),
        );
        for (h_name, h) in hand_offs(d) {
            let (from, to) = (text(h, "from"), text(h, "to"));
            let touches =
                from.as_deref() == Some(name.as_str()) || to.as_deref() == Some(name.as_str());
            if !touches {
                continue;
            }
            for end in [from, to].into_iter().flatten() {
                if pool(d, &end).is_some() && !named.contains(&end) {
                    named.push(end);
                }
            }
            if let Some(c) = carries_of(h)
                && c != kind
            {
                out.push(Diagnostic::error(
                    "serving/a-cache-carrying-the-wrong-thing",
                    field_span(h, "carries"),
                    format!(
                        "The hand-off '{h_name}' carries '{c}' to or from '{name}', and '{name}' \
                         keeps '{kind}': what goes in or out of a cache is what it keeps."
                    ),
                    format!("Write `carries: {kind}`, or hand '{c}' to a keep of kind '{c}'."),
                ));
            }
        }
        if !named.is_empty() {
            continue;
        }
        // Otherwise: the pools a request starts on, for a scorer that looks
        // at the keep, or else every pool.
        let mut readers: Vec<String> = edges::readers_of(cat, r, name)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        if readers.is_empty() {
            readers = map_of(d, "pools")
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
        }
        let mut listed = false;
        let mut lacking = Vec::new();
        for p in &readers {
            let Some(e) = engine(d, p) else { continue };
            match lookup(cat, &e, "keeps", &kind) {
                Lookup::Listed(_) => listed = true,
                Lookup::NotListed => lacking.push(format!("'{e}'")),
                Lookup::NoRecord => {}
            }
        }
        lacking.sort();
        lacking.dedup();
        if listed || lacking.is_empty() {
            continue;
        }
        out.push(Diagnostic::error(
            "serving/a-cache-carrying-the-wrong-thing",
            field_span(k, "kind"),
            format!(
                "'{name}' keeps '{kind}', and no engine that reads it lists '{kind}' under \
                 `keeps:` (not {}): nothing that reads it would know what it holds.",
                lacking.join(", ")
            ),
            format!(
                "Write the `kind:` an engine that reads it lists under `keeps:`, or add '{kind}' \
                 there with its source."
            ),
        ));
    }
}

// ---------------------------------------------------------------------------
// Rule 8: a hand-off nothing needs.

fn unit_devices(p: &Node) -> i64 {
    let unit = p.get("unit");
    let int = |n: Option<&Node>| match n.map(|n| &n.value) {
        Some(pact_doc::Value::Int(i)) => *i,
        _ => 1,
    };
    let parallel: i64 = unit
        .and_then(|u| map_of(u, "parallel"))
        .map(|m| m.values().map(|e| int(Some(&e.node))).product())
        .unwrap_or(1);
    let devices =
        int(unit.and_then(|u| u.get("devices-per-pod"))) * int(unit.and_then(|u| u.get("pods")));
    // A unit of several members holds the sum of their devices.
    let members = i64::try_from(super::fit::unit_devices(p)).unwrap_or(i64::MAX);
    parallel.max(devices).max(members)
}

fn nothing_needs(r: &Merged, all: &[Edge], out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    for (name, h) in hand_offs(d) {
        let key_span = r
            .node
            .get("hand-offs")
            .and_then(Node::as_map)
            .and_then(|m| m.get(name.as_str()))
            .map_or_else(|| h.span.clone(), |e| e.key_span.clone());
        // Inside one pool, or between two ends: never both.
        if text(h, "within").is_some() && (text(h, "from").is_some() || text(h, "to").is_some()) {
            out.push(Diagnostic::error(
                "serving/a-hand-off-with-two-shapes",
                key_span,
                format!(
                    "The hand-off '{name}' says both `within:` (it moves inside one pool's unit) \
                     and `from:`/`to:` (it moves between two ends). It is one or the other."
                ),
                "Keep `within: <pool>` for a hand-off inside one unit, or `from:` and `to:` for \
                 one between two pools or kept stores — not both."
                    .to_string(),
            ));
            continue;
        }
        // An end that names nothing is the schema's refusal; saying here
        // what it is would describe something that is not there.
        if let Some(within) = text(h, "within")
            && pool(d, &within).is_none()
        {
            continue;
        }
        let needed = if let Some(within) = text(h, "within") {
            all.iter()
                .any(|e| e.family == Family::Unit && e.from == within)
                || pool(d, &within).is_some_and(|p| unit_devices(p) > 1)
        } else {
            let (Some(from), Some(to)) = (text(h, "from"), text(h, "to")) else {
                continue;
            };
            all.iter().any(|e| match e.family {
                Family::Cut => e.from == from && e.to == to,
                Family::Keep => {
                    let home = keep(d, &e.from).and_then(|k| text(k, "home"));
                    (e.from == from && e.to == to)
                        || (e.from == to && e.to == from)
                        || (home.as_deref() == Some(from.as_str()) && e.to == to)
                }
                Family::Unit => false,
            })
        };
        if needed {
            continue;
        }
        let ends = match (text(h, "within"), text(h, "from"), text(h, "to")) {
            (Some(w), _, _) => format!("moves inside '{w}', whose unit is one device"),
            (None, Some(f), Some(t)) => format!("joins '{f}' to '{t}'"),
            _ => "joins nothing".to_string(),
        };
        out.push(Diagnostic::warning(
            "serving/a-hand-off-nothing-needs",
            r.node
                .get("hand-offs")
                .and_then(Node::as_map)
                .and_then(|m| m.get(name.as_str()))
                .map_or_else(|| h.span.clone(), |e| e.key_span.clone()),
            format!(
                "The hand-off '{name}' {ends}, and no route step, kept state or unit needs \
                 anything to pass that way: it says how something travels that never does."
            ),
            "Delete it, or add the route step (`route.then:`), the keep or the pool it was \
             written for."
                .to_string(),
        ));
    }
}

// ---------------------------------------------------------------------------
// Rules 9 and 10: tenants and fingerprints.

/// Whether one kept entry is shared between the requests that read it.
fn shared(k: &Node) -> Option<String> {
    match text(k, "shared-as").as_deref() {
        Some("private") | None => None,
        Some(w @ ("dedup" | "copy-on-write" | "base-plus-delta" | "sharded" | "shared-live")) => {
            Some(w.to_string())
        }
        Some(_) => None,
    }
}

/// Whose requests never read each other's entries; left out, each tenant's.
fn kept_apart_by(k: &Node) -> String {
    match text(k, "kept-apart-by").as_deref() {
        Some(w @ ("tenant" | "project" | "caller" | "nothing")) => w.to_string(),
        Some(_) | None => "tenant".to_string(),
    }
}

fn tenants_and_fingerprints(r: &Merged, out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    let Some(keeps) = map_of(d, "keeps") else {
        return;
    };
    for (name, entry) in keeps {
        let k = &entry.node;
        // 9.
        if kept_apart_by(k) == "nothing" && text(k, "because").is_none() {
            out.push(Diagnostic::warning(
                "serving/a-cache-shared-across-tenants",
                field_span(k, "kept-apart-by"),
                format!(
                    "'{name}' is shared across everyone (`kept-apart-by: nothing`), and nothing \
                     says why that is safe: from how fast it is answered, one tenant's request \
                     can tell what another tenant asked."
                ),
                "Write `because:` with why sharing it is safe here — `because: every entry is \
                 public documentation` — or keep it apart by `tenant`."
                    .to_string(),
            ));
        }
        // 10.
        let Some(valid) = k.get("valid-while") else {
            continue;
        };
        let reach = keep_reach(k);
        let how_shared = shared(k);
        if reach == Reach::Unit && how_shared.is_none() {
            continue;
        }
        let keys = words(Some(valid));
        if keys.iter().any(|w| w == "fingerprint") {
            continue;
        }
        let why = match (reach, how_shared) {
            (Reach::Unit, Some(w)) => format!("is shared between requests (`shared-as: {w}`)"),
            (_, Some(w)) => format!("is read beyond one unit and shared (`shared-as: {w}`)"),
            _ => "is read beyond one unit".to_string(),
        };
        out.push(Diagnostic::error(
            "serving/a-keep-shared-across-fingerprints",
            field_span(k, "valid-while"),
            format!(
                "'{name}' {why}, and `valid-while` lists [{}] without `fingerprint`: an entry \
                 written under one model, cache layout or engine build could be read under \
                 another.",
                keys.join(", ")
            ),
            "Add `fingerprint` to `valid-while:` — `valid-while: [fingerprint]` — or leave the \
             line out, which keys every entry by the whole fingerprint."
                .to_string(),
        ));
    }
}

// ---------------------------------------------------------------------------
// Rule 12: names records hold.

fn names(cat: &Catalogue, r: &Merged, out: &mut Vec<Diagnostic>) {
    let d = &r.node;
    if let Some(keeps) = map_of(d, "keeps") {
        for (name, entry) in keeps {
            for (tier, t) in edges::tiers(&entry.node) {
                let Some(store) = text(t, "store") else {
                    continue;
                };
                if cat.records("stores", &store).is_some() {
                    continue;
                }
                let known: Vec<String> = cat
                    .subject("stores")
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                out.push(Diagnostic::error(
                    "serving/a-name-for-nothing",
                    field_span(t, "store"),
                    format!(
                        "The tier '{tier}' of '{name}' lives in the store '{store}', and there \
                         is no store of that name under `records/stores/`."
                    ),
                    if known.is_empty() {
                        format!("Add `records/stores/{store}.yaml` describing the store.")
                    } else {
                        format!(
                            "Name one of {}, or add `records/stores/{store}.yaml`.",
                            known.join(", ")
                        )
                    },
                ));
            }
        }
    }
    let Some(cluster) = text(d, "cluster").and_then(|c| cat.cluster(&c).map(|n| (c, n))) else {
        return;
    };
    let classes: Vec<String> = map_of(cluster.1, "link-classes")
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    for (name, h) in hand_offs(d) {
        let Some(class) = text(h, "link-class") else {
            continue;
        };
        if classes.contains(&class) {
            continue;
        }
        out.push(Diagnostic::error(
            "serving/a-name-for-nothing",
            field_span(h, "link-class"),
            format!(
                "The hand-off '{name}' uses the link class '{class}', and the cluster '{}' has \
                 no link class of that name.",
                cluster.0
            ),
            if classes.is_empty() {
                format!(
                    "Add '{class}' under `link-classes:` in clusters/{}/cluster.yaml, or leave \
                     the line out.",
                    cluster.0
                )
            } else {
                format!("Name one of {}.", classes.join(", "))
            },
        ));
    }
}

// ---------------------------------------------------------------------------
// Rule 11: live writes to topology.

/// What a written path says, when it says which work runs where.
fn topology_part(path: &str) -> Option<&'static str> {
    let segs: Vec<&str> = path.split('.').map(str::trim).collect();
    match segs.as_slice() {
        ["work", ..] => Some("the work a request needs"),
        ["pools", _, "runs", ..] => Some("which work a pool does"),
        ["pools", _, "can-run", ..] => Some("which work a pool is able to do"),
        ["pools", _, "models", ..] => Some("which models a pool loads"),
        ["pools", _, "unit", "members", ..] => Some("which members make up a unit"),
        // A place that holds one of those holds it too: writing the whole of
        // it writes what is inside.
        ["pools"] => Some("every pool, with the work each does and the models it loads"),
        ["pools", _] => Some("the whole pool, with the work it does and the models it loads"),
        ["pools", _, "unit"] => Some("the whole unit, with the members that make it up"),
        _ => None,
    }
}

/// A path is dotted names — `pools.readers.settings.batch.max-wait` — each
/// of letters, digits and dashes; never brackets or slashes.
fn reads_as_a_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Rule 11, and what a change writes held to the deployment.
///
/// `merged` is `true` for a deployment (its pool names are real) and `false`
/// for a package's `shape:`, whose pool names are roles: there only the
/// spelling and the topology are held.
fn live_writes(cat: &Catalogue, d: &Node, merged: bool, out: &mut Vec<Diagnostic>) {
    let Some(changes) = d.get("changes").and_then(Node::as_list) else {
        return;
    };
    for c in changes {
        let Some(path) = text(c, "writes") else {
            continue;
        };
        let does = text(c, "does").unwrap_or_else(|| "this change".to_string());
        if let Some(what) = topology_part(&path) {
            out.push(Diagnostic::error(
                "serving/a-live-write-to-topology",
                field_span(c, "writes"),
                format!(
                    "The change '{does}' writes '{path}', which says {what}: changing it while \
                     serving can need a hand-off, a cache or a check nobody made, so it is never \
                     changed live."
                ),
                "Make it a new revision of the deployment instead, or let the change write what \
                 may move while serving — a count such as `replicas.pools.<pool>`, or a setting."
                    .to_string(),
            ));
            continue;
        }
        let place = super::time::place_of(cat.schema, &path).filter(|_| reads_as_a_path(&path));
        if place.is_none() {
            out.push(Diagnostic::error(
                "serving/a-name-for-nothing",
                field_span(c, "writes"),
                format!(
                    "The change '{does}' writes '{path}', and a deployment has no such place, \
                     so nothing says what the change moves."
                ),
                "Name the line it writes by its path in the deployment, one name per level \
                 joined by dots — `replicas.pools.readers`, `pools.readers.settings.batch.max-wait`."
                    .to_string(),
            ));
            continue;
        }
        if !merged {
            continue;
        }
        let segs: Vec<&str> = path.split('.').collect();
        if let ["pools", pool, ..] = segs.as_slice()
            && d.get("pools").and_then(|p| p.get(pool)).is_none()
        {
            out.push(Diagnostic::error(
                "serving/a-name-for-nothing",
                field_span(c, "writes"),
                format!(
                    "The change '{does}' writes '{path}', and this deployment has no pool \
                     '{pool}'."
                ),
                format!(
                    "Name one of its pools: {}.",
                    map_of(d, "pools")
                        .map(|m| m.keys().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default()
                ),
            ));
            continue;
        }
        let Some((owner, setting)) = place.and_then(|p| p.setting) else {
            continue;
        };
        let Some(engine) = super::at(d, &format!("{owner}.engine")).and_then(text_of) else {
            continue;
        };
        match lookup(cat, &engine, "settings", &setting) {
            Lookup::NoRecord => {}
            Lookup::NotListed => out.push(Diagnostic::error(
                "serving/a-name-for-nothing",
                field_span(c, "writes"),
                format!(
                    "The change '{does}' writes the setting '{setting}' of '{owner}', and the \
                     engine '{engine}' lists no setting of that name."
                ),
                format!(
                    "Name a setting the record of '{engine}' lists under `settings:`, by its \
                     neutral name."
                ),
            )),
            Lookup::Listed(token) => {
                let bound = token.node.get("bound-at").and_then(text_of);
                if bound.as_deref().is_none_or(|b| b == "start") {
                    out.push(super::decide_on(
                        token.basis,
                        Diagnostic::error(
                            "serving/bound-at-wider-than-the-engine",
                            field_span(c, "writes"),
                            format!(
                                "The change '{does}' writes '{setting}' of '{owner}' while \
                                 serving, and the engine '{engine}' {} — it takes a new value \
                                 only when the pool starts again.",
                                if bound.is_some() {
                                    "binds it at `start`".to_string()
                                } else {
                                    "says nothing about when it is bound, which means `start`"
                                        .to_string()
                                }
                            ),
                            "Make it a new revision of the deployment, or write a setting the \
                             engine binds `live` or later."
                                .to_string(),
                        ),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_under_the_assignment_is_topology_and_a_count_is_not() {
        assert!(topology_part("pools.readers.runs").is_some());
        assert!(topology_part("pools.readers.can-run").is_some());
        assert!(topology_part("pools.readers.models").is_some());
        assert!(topology_part("pools.readers.unit.members.ffn").is_some());
        assert!(topology_part("work.draft.model").is_some());
        assert!(topology_part("replicas.pools.readers").is_none());
        assert!(topology_part("pools.readers.settings.spec.drafts-per-round").is_none());
        assert!(topology_part("pools.readers.unit.parallel.tp").is_none());
    }

    #[test]
    fn shared_words_are_read_as_written() {
        let k = |s: &str| pact_doc::parse_yaml(s, camino::Utf8Path::new("k.yaml")).unwrap();
        assert_eq!(shared(&k("shared-as: private\n")), None);
        assert_eq!(shared(&k("kind: kv\n")), None);
        assert_eq!(shared(&k("shared-as: dedup\n")).as_deref(), Some("dedup"));
        assert_eq!(kept_apart_by(&k("kind: kv\n")), "tenant");
        assert_eq!(kept_apart_by(&k("kept-apart-by: nothing\n")), "nothing");
    }
}
