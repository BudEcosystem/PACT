//! Typed ports and their compatibility (docs/102 §4.4, §7.2, §7.4 V19).
//!
//! **Ports.** Every work has an `in` port and an `out` port per payload:
//! in, what arrives — `request` at a work a request starts at, and what each
//! route step into it `carries:` (`tokens` when it says nothing); out, what
//! each step out of it carries, and `answer` at the work the route answers
//! from. A port's cadence is its step's (the coarser of its two works'
//! `hands-on-every`, the coarsest of several steps), `request` for a
//! request, and the work's own for an answer.
//!
//! **Attributes.** A payload's attributes are its token's `attributes:` in
//! the engine record of the pool that runs the work, each valued from that
//! pool and the model it loads ([`attribute`]), or `unknown`:
//!
//! | Attribute | Read from, first that says |
//! |---|---|
//! | `number-format` | the pool's `precision.<payload>`; the model row's `checkpoint-precision` |
//! | `model-<fact>` | the model row's `facts.<fact>` (`model-fingerprint` is `facts.fingerprint`) |
//! | any other `<a>` | a setting of the pool named `<a>` or ending `.<a>` (`cache.block-size`); the model row's `facts.<a>` |
//!
//! The model is the work's `model:`, else the pool's one model. A work run by
//! several pools has a value where they all agree, `unknown` where they do
//! not.
//!
//! **State fingerprint** (docs/102 §4.4). A payload the engine marks
//! `engine-state: yes` is that engine's working state, and only an engine in
//! the same state can use it. Its port carries the fingerprint of that state:
//! `sha256:` of the parts that are known — each attribute, the `model`, the
//! `engine` (`<record>@<build>`, which fixes its wire format), the
//! `connector` it moves by, and the `parallel-layout` — with the parts that
//! are not known listed beside it. Two ports whose fingerprints differ are
//! two states; a fingerprint with an unknown part decides nothing.
//!
//! **Compatibility** of a cut edge (V19): for each route step it came from,
//! the sending work's `out` port on the sending pool against the receiving
//! work's `in` port on the receiving pool. `no` when a known attribute
//! differs on the two ends ([`meet`]); `unknown` when an attribute is
//! unknown on either end, or neither engine lists the payload; `yes`
//! otherwise. An attribute nothing sets on either end is the engine's own
//! value on both when both ends run one engine record at one build on one
//! platform and device class, and so agrees. No record section names a converter (docs/102 §4.4's
//! enforcer) yet, so nothing sits between two ports. A `no` is refused at
//! the route step as `serving/ports-that-do-not-meet`, naming the attribute
//! and both values ([`super::check`]). So is an `unknown` when the payload
//! is an engine's working state (`engine-state: yes`): only an engine shown
//! to be in the same state may read it.
//!
//! A **keep edge** meets the same way: the pools that write the store (its
//! `home`, else the pools a hand-off moves something into it from) against
//! the pool that reads it ([`meet_keep`]); a store whose writer is its reader
//! meets itself. With no writer known it is `unknown`, and not refused: the
//! store's own format is not a fact the records hold.

use std::collections::{BTreeMap, BTreeSet};

use pact_doc::Node;

use super::{Compatible, Direction, EdgeNode, PortNode, WorkNode, ids};
use crate::serving::capability;
use crate::serving::edges::{self, coarser, hands_on_every};
use crate::serving::{Catalogue, Merged, at, cadence_order, text_of, words};

/// What arrives at a work a request starts at.
pub const REQUEST: &str = "request";
/// What leaves the work the route answers from.
pub const ANSWER: &str = "answer";
/// What a route step carries when it says nothing.
pub const TOKENS: &str = "tokens";
/// An attribute or a part nothing says.
pub const UNKNOWN: &str = "unknown";

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn pool_node<'a>(merged: &'a Merged, pool: &str) -> Option<&'a Node> {
    merged.node.get("pools").and_then(|p| p.get(pool))
}

/// The payload token `payload` of the engine of pool `pool`, under its key.
fn payload_token<'a>(cat: &Catalogue<'a>, merged: &Merged, pool: &str, payload: &str) -> Option<&'a Node> {
    let key = super::tokens::capability_key(cat, merged, pool)?;
    capability::found_under(cat, &key, "payloads", payload).map(|f| f.token.node)
}

/// The attributes a payload has on pool `pool`'s engine, in the order the
/// token writes them.
fn attributes_of(cat: &Catalogue, merged: &Merged, pool: &str, payload: &str) -> Option<Vec<String>> {
    payload_token(cat, merged, pool, payload).map(|t| words(t.get("attributes")))
}

/// The model work `work` uses on pool `pool`: its own `model:`, else the
/// pool's one model.
fn model_of(merged: &Merged, pool: &str, work: &str) -> Option<String> {
    if let Some(m) = at(&merged.node, &format!("work.{work}.model")).and_then(text_of) {
        return Some(m);
    }
    let models = words(pool_node(merged, pool).and_then(|p| p.get("models")));
    (models.len() == 1).then(|| models[0].clone())
}

/// One attribute's value on one end, with where it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Valued {
    pub value: String,
    /// Where it was read — `pools.readers.precision.kv`,
    /// `catalog.yaml#models/chat-model-b checkpoint-precision`.
    pub from: String,
}

/// The value of attribute `name` of `payload`, for work `work` run on pool
/// `pool` (see the module notes). `None` when nothing says.
pub fn attribute(cat: &Catalogue, merged: &Merged, pool: &str, work: &str, payload: &str, name: &str) -> Option<Valued> {
    let p = pool_node(merged, pool)?;
    let model = model_of(merged, pool, work);
    let row = model.as_deref().and_then(|m| cat.model(m));
    let from_row = |field: &str| -> Option<Valued> {
        let value = row.and_then(|r| at(r, field)).and_then(text_of)?;
        Some(Valued {
            value,
            from: format!("catalog.yaml#models/{} {field}", model.clone().unwrap_or_default()),
        })
    };
    if name == "number-format" {
        if let Some(v) = at(p, &format!("precision.{payload}")).and_then(text_of) {
            return Some(Valued {
                value: v,
                from: format!("pools.{pool}.precision.{payload}"),
            });
        }
        return from_row("checkpoint-precision");
    }
    if let Some(fact) = name.strip_prefix("model-") {
        return from_row(&format!("facts.{fact}"));
    }
    let suffix = format!(".{name}");
    if let Some((neutral, value)) = super::fields::entries(p.get("settings"))
        .into_iter()
        .find(|(k, _)| k.as_str() == name || k.ends_with(&suffix))
        .and_then(|(k, v)| text_of(v).map(|t| (k.clone(), t)))
    {
        return Some(Valued {
            value,
            from: format!("pools.{pool}.settings.{neutral}"),
        });
    }
    from_row(&format!("facts.{name}"))
}

/// The value of an attribute for a work run by several pools: theirs where
/// they all agree.
fn agreed(cat: &Catalogue, merged: &Merged, pools: &[String], work: &str, payload: &str, name: &str) -> Option<String> {
    let mut values = pools.iter().map(|p| attribute(cat, merged, p, work, payload, name).map(|v| v.value));
    let first = values.next()??;
    values.all(|v| v.as_deref() == Some(first.as_str())).then_some(first)
}

/// The state fingerprint of an engine-state payload on `pools`: `sha256:`
/// of the known parts, and the unknown ones.
fn fingerprint(
    cat: &Catalogue,
    merged: &Merged,
    pools: &[String],
    work: &str,
    attributes: &BTreeMap<String, String>,
) -> (String, Vec<String>) {
    let mut parts: BTreeMap<String, String> = attributes.clone();
    let one = |f: &dyn Fn(&str) -> Option<String>| -> String {
        let values: BTreeSet<Option<String>> = pools.iter().map(|p| f(p)).collect();
        match values.into_iter().collect::<Vec<_>>().as_slice() {
            [Some(v)] => v.clone(),
            _ => UNKNOWN.to_string(),
        }
    };
    parts.insert("model".into(), one(&|p| model_of(merged, p, work)));
    parts.insert(
        "engine".into(),
        one(&|p| {
            let k = super::tokens::key(cat, merged, p);
            Some(format!("{}@{}", k.engine, k.build?))
        }),
    );
    parts.insert("connector".into(), one(&|p| super::tokens::key(cat, merged, p).connector));
    parts.insert(
        "parallel-layout".into(),
        one(&|p| {
            let layout = super::tokens::key(cat, merged, p).layout;
            Some(if layout.is_empty() {
                "none".to_string()
            } else {
                layout.iter().map(|(a, n)| format!("{a}={n}")).collect::<Vec<_>>().join(",")
            })
        }),
    );
    let unknown: Vec<String> = parts.iter().filter(|(_, v)| *v == UNKNOWN).map(|(k, _)| k.clone()).collect();
    let known: serde_json::Map<String, serde_json::Value> = parts
        .into_iter()
        .filter(|(_, v)| v != UNKNOWN)
        .map(|(k, v)| (k, serde_json::Value::String(v)))
        .collect();
    (super::json::digest_of(&serde_json::Value::Object(known)), unknown)
}

/// The `(direction, payload, cadence)` of every port of work `work`.
fn port_shapes(cat: &Catalogue, merged: &Merged, work: &str) -> Vec<(Direction, String, String)> {
    let d = &merged.node;
    let order = cadence_order(cat.schema);
    let mut out: Vec<(Direction, String, String)> = Vec::new();
    let mut add = |direction: Direction, payload: String, cadence: String| {
        match out.iter_mut().find(|(dir, p, _)| *dir == direction && *p == payload) {
            Some(found) => {
                if let Some(c) = coarser(&order, Some(&found.2), Some(&cadence)) {
                    found.2 = c;
                }
            }
            None => out.push((direction, payload, cadence)),
        }
    };
    if edges::starts(d).iter().any(|s| s == work) {
        add(Direction::In, REQUEST.to_string(), "request".to_string());
    }
    for (a, b, step) in edges::steps(d) {
        if a != work && b != work {
            continue;
        }
        let payload = text(step, "carries").unwrap_or_else(|| TOKENS.to_string());
        let (ca, cb) = (hands_on_every(d, &a), hands_on_every(d, &b));
        let cadence = coarser(&order, Some(&ca), Some(&cb)).unwrap_or(ca);
        if a == work {
            add(Direction::Out, payload.clone(), cadence.clone());
        }
        if b == work {
            add(Direction::In, payload, cadence);
        }
    }
    if at(d, "route.answers-from").and_then(text_of).as_deref() == Some(work) {
        add(Direction::Out, ANSWER.to_string(), hands_on_every(d, work));
    }
    out
}

/// The ports of work `work`, sorted by id.
pub fn ports(cat: &Catalogue, merged: &Merged, work: &str) -> Vec<PortNode> {
    let mut pools = crate::serving::route::pools_running(&merged.node, work);
    pools.sort();
    let mut out: Vec<PortNode> = port_shapes(cat, merged, work)
        .into_iter()
        .map(|(direction, payload, cadence)| {
            let names: Vec<String> = pools
                .iter()
                .filter_map(|p| attributes_of(cat, merged, p, &payload))
                .flatten()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let attributes: BTreeMap<String, String> = names
                .iter()
                .map(|a| {
                    let v = agreed(cat, merged, &pools, work, &payload, a).unwrap_or_else(|| UNKNOWN.to_string());
                    (a.clone(), v)
                })
                .collect();
            let state = pools.iter().any(|p| {
                payload_token(cat, merged, p, &payload)
                    .and_then(|t| t.get("engine-state"))
                    .and_then(text_of)
                    .as_deref()
                    == Some("yes")
            });
            let (fingerprint, unknown) = if state {
                let (f, u) = fingerprint(cat, merged, &pools, work, &attributes);
                (Some(f), u)
            } else {
                let u = attributes.iter().filter(|(_, v)| *v == UNKNOWN).map(|(k, _)| k.clone()).collect();
                (None, u)
            };
            PortNode {
                id: ids::port(&merged.name, work, direction.word(), &payload),
                direction: Some(direction),
                payload,
                cadence,
                attributes,
                fingerprint,
                unknown,
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// One attribute the two ends of a hand-on do not agree on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Differ {
    pub attribute: String,
    pub sending: Valued,
    pub receiving: Valued,
}

/// Whether the out port of `from_work` on `from_pool` meets the in port of
/// `to_work` on `to_pool`, for `payload`; and, when it does not, where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meeting {
    pub compatible: Compatible,
    pub differ: Vec<Differ>,
    /// The attributes neither end, or only one, says.
    pub unknown: Vec<String>,
}

/// Whether two pools run one engine record at one build, on one platform
/// and device class: what neither sets is then the same on both.
fn same_engine(cat: &Catalogue, merged: &Merged, a: &str, b: &str) -> bool {
    let (ka, kb) = (super::tokens::key(cat, merged, a), super::tokens::key(cat, merged, b));
    !ka.engine.is_empty()
        && ka.build.is_some()
        && (&ka.engine, &ka.build, &ka.platform, &ka.device_class) == (&kb.engine, &kb.build, &kb.platform, &kb.device_class)
}

/// V19 on one hand-on (see the module notes).
pub fn meet(
    cat: &Catalogue,
    merged: &Merged,
    (from_pool, from_work): (&str, &str),
    (to_pool, to_work): (&str, &str),
    payload: &str,
) -> Meeting {
    let sent = attributes_of(cat, merged, from_pool, payload);
    let received = attributes_of(cat, merged, to_pool, payload);
    if sent.is_none() && received.is_none() {
        return Meeting {
            compatible: Compatible::Unknown,
            differ: Vec::new(),
            unknown: Vec::new(),
        };
    }
    let names: BTreeSet<String> = sent.into_iter().chain(received).flatten().collect();
    let same = same_engine(cat, merged, from_pool, to_pool);
    let mut differ = Vec::new();
    let mut unknown = Vec::new();
    for name in names {
        let a = attribute(cat, merged, from_pool, from_work, payload, &name);
        let b = attribute(cat, merged, to_pool, to_work, payload, &name);
        match (a, b) {
            (Some(a), Some(b)) if a.value != b.value => differ.push(Differ {
                attribute: name,
                sending: a,
                receiving: b,
            }),
            (Some(_), Some(_)) => {}
            // Nothing sets it on either end, and both ends are one engine
            // build on one platform and class: each holds the engine's own
            // value, which is one value.
            (None, None) if same => {}
            _ => unknown.push(name),
        }
    }
    let compatible = if !differ.is_empty() {
        Compatible::No
    } else if !unknown.is_empty() {
        Compatible::Unknown
    } else {
        Compatible::Yes
    };
    Meeting {
        compatible,
        differ,
        unknown,
    }
}

/// Whether pool `pool`'s engine marks `payload` as its own working state
/// (`engine-state: yes`).
pub fn is_engine_state(cat: &Catalogue, merged: &Merged, pool: &str, payload: &str) -> bool {
    payload_token(cat, merged, pool, payload)
        .and_then(|t| t.get("engine-state"))
        .and_then(text_of)
        .as_deref()
        == Some("yes")
}

/// The pools whose engines write what kept store `keep` holds: its `home`,
/// else every pool a hand-off moves something into it from. Sorted.
pub fn producers(merged: &Merged, keep: &str) -> Vec<String> {
    let d = &merged.node;
    if let Some(home) = at(d, &format!("keeps.{keep}.home")).and_then(text_of) {
        return vec![home];
    }
    let mut out: Vec<String> = d
        .get("hand-offs")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter(|(_, h)| h.node.get("to").and_then(text_of).as_deref() == Some(keep))
        .filter_map(|(_, h)| h.node.get("from").and_then(text_of))
        .filter(|p| pool_node(merged, p).is_some())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// V19 on a keep edge: the store's producers against the pool reading it,
/// each through [`meet`]; unknown when no producer is known.
pub fn meet_keep(cat: &Catalogue, merged: &Merged, keep: &str, to_pool: &str, payload: &str) -> Option<(String, Meeting)> {
    let mut worst: Option<(String, Meeting)> = None;
    for p in producers(merged, keep) {
        let m = if p == to_pool {
            Meeting { compatible: Compatible::Yes, differ: Vec::new(), unknown: Vec::new() }
        } else {
            meet(cat, merged, (&p, ""), (to_pool, ""), payload)
        };
        let rank = |c: Compatible| match c {
            Compatible::No => 2,
            Compatible::Unknown => 1,
            Compatible::Yes => 0,
        };
        if worst.as_ref().is_none_or(|(_, w)| rank(m.compatible) > rank(w.compatible)) {
            worst = Some((p, m));
        }
    }
    worst
}

/// Whether the two ends of `edge` meet: for a cut edge, the worst of its
/// steps ([`meet`]); for a keep edge, the store's producers against the pool
/// ([`meet_keep`]); unknown for a unit edge.
pub fn compatible(cat: &Catalogue, merged: &Merged, edge: &EdgeNode, _works: &[WorkNode]) -> Compatible {
    if edge.family == "keep" {
        let payload = edge.payload.clone().unwrap_or_else(|| TOKENS.to_string());
        return meet_keep(cat, merged, &edge.from.name, &edge.to.name, &payload).map_or(Compatible::Unknown, |(_, m)| m.compatible);
    }
    if edge.family != "cut" || edge.steps.is_empty() {
        return Compatible::Unknown;
    }
    let payload = edge.payload.clone().unwrap_or_else(|| TOKENS.to_string());
    let mut worst = Compatible::Yes;
    for (a, b) in &edge.steps {
        match meet(cat, merged, (&edge.from.name, a), (&edge.to.name, b), &payload).compatible {
            Compatible::No => return Compatible::No,
            Compatible::Unknown => worst = Compatible::Unknown,
            Compatible::Yes => {}
        }
    }
    worst
}
