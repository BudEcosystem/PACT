//! **How each cut edge is carried** (docs/102 §6.6): the stage contract both
//! engines take, or the entry of a record's `hand-off-protocol:` for the
//! payload and the connector the edge resolves to.
//!
//! Owner: slice S2 (phases 3-4). [`super::build::resolve`] calls [`fill`] once
//! every node is built and signs the edges again afterwards, so what is
//! filled in here is in each edge's `sig`.
//!
//! **Which edges.** A cut edge between two pools of the deployment (an edge
//! into or out of a pool run `outside: yes` needs no completion, so nothing
//! of the deployment carries it) that a written hand-off completes. Its
//! payload need not be engine state: any hand-off whose ends' records list a
//! way of handing that payload over is carried by it.
//!
//! **Which entry.** Each end's capability key is the pool's
//! ([`super::tokens::capability_key`]); the entry is looked up under it with
//! [`capability::found_under`], so the engine record and every
//! `records/engine-plugins/` record installed under the key are read, and a
//! token's `versions:` are held to the build. The key `<payload>/<connector>`
//! is the hand-off's written `protocol:`, else the one entry every end lists
//! at an exposure the site allows ([`super::tokens::protocol_of`], the same
//! answer the capability key's connector part and the state fingerprint
//! already use, so the three never disagree). When both ends list the entry,
//! the producer's (the `from` end's) is copied.
//!
//! **The stage contract.** When every end lists `stage-contract` (on its
//! record or an installed plugin), `stage_contract` is `true`: the route
//! walker forwards one opaque token and needs no map. The connector and its
//! entry are still recorded when the records resolve one, so a reader sees
//! both; a stage contract with no entry is recorded as `sequential-forward`
//! (one call per stage, each given the token the previous one returned) with
//! a `null` entry.
//!
//! **The entry, as data.** Only the moves of the dispatch kernel are copied —
//! `producer-request`, `consumer-request`, `both-requests`, `copy`,
//! `member-facts`, `on-producer-failure` — as canonical JSON (object keys
//! sorted at every depth), so the same records compile to the same bytes
//! whatever order their keys were written in. The entry's `source:`,
//! `versions:`, `exposure:` and the rest are facts about the record, not
//! moves, and stay in the record.

use pact_doc::Node;
use serde_json::Value;

use super::{CompletionFact, ProtocolUse, ResolvedDeployment};
use crate::serving::capability::{self, Key};
use crate::serving::{Catalogue, Merged, text_of};

/// The section an engine (or a plugin) lists its ways of handing over in.
pub const SECTION: &str = "hand-off-protocol";

/// The section that says an engine takes the stage contract.
pub const STAGE_CONTRACT: &str = "stage-contract";

/// The fields of a `hand-off-protocol` entry that are moves of the dispatch
/// kernel, copied into [`ProtocolUse::entry`]; every other field of the
/// entry is a fact about the record.
pub const MOVES: [&str; 6] = [
    "both-requests",
    "consumer-request",
    "copy",
    "member-facts",
    "on-producer-failure",
    "producer-request",
];

/// What the stage contract is dispatched as when no entry says otherwise.
pub const STAGE_DISPATCH: &str = "sequential-forward";

/// Fill `EdgeNode::protocol` on every cut edge of `rd` whose engines say how
/// it is handed over (see the module notes). Leaves an edge it cannot say
/// anything of as it is.
pub fn fill(cat: &Catalogue, merged: &Merged, rd: &mut ResolvedDeployment) {
    for e in &mut rd.edges {
        if e.family != "cut" || e.from.kind != "pool" || e.to.kind != "pool" || !e.needs_completion {
            continue;
        }
        let (Some(payload), Some(CompletionFact::Written(hand_off))) = (e.payload.as_deref(), e.completion.as_ref()) else {
            continue;
        };
        let Some(h) = merged.node.get("hand-offs").and_then(|m| m.get(hand_off)) else {
            continue;
        };
        e.protocol = carried(cat, merged, h, payload, &e.from.name, &e.to.name);
    }
}

/// How the hand-off `h`, carrying `payload` from pool `from` to pool `to`,
/// is carried: `None` when neither a stage contract nor an entry says.
pub fn carried(cat: &Catalogue, merged: &Merged, h: &Node, payload: &str, from: &str, to: &str) -> Option<ProtocolUse> {
    let keys: Vec<Key> = [from, to]
        .iter()
        .filter_map(|p| super::tokens::capability_key(cat, merged, p))
        .collect();
    if keys.len() != 2 {
        return None;
    }
    let mut engines: Vec<String> = keys.iter().map(|k| k.engine.clone()).collect();
    engines.dedup();
    let contract = keys.iter().all(|k| capability::found_under(cat, k, STAGE_CONTRACT, "").is_some());
    let protocol = super::tokens::protocol_of(cat, merged, h, payload, &engines);
    let found = protocol.as_deref().and_then(|p| {
        let connector = p.split_once('/').map(|(_, c)| c);
        let producer = keys[0].clone().with_connector(connector);
        capability::found_under(cat, &producer, SECTION, p)
    });
    match found {
        Some(f) => Some(ProtocolUse {
            connector: f.name.split_once('/').map_or(f.name, |(_, c)| c).to_string(),
            dispatch: f.token.node.get("dispatch").and_then(text_of).unwrap_or_default(),
            entry: moves_of(f.token.node),
            stage_contract: contract,
            plugin: f.plugin.map(str::to_string),
        }),
        None if contract => Some(ProtocolUse {
            connector: protocol
                .as_deref()
                .and_then(|p| p.split_once('/'))
                .map(|(_, c)| c.to_string())
                .or_else(|| keys[0].connector.clone())
                .unwrap_or_default(),
            dispatch: STAGE_DISPATCH.to_string(),
            entry: Value::Null,
            stage_contract: true,
            plugin: None,
        }),
        None => None,
    }
}

/// The moves of an entry ([`MOVES`]), as canonical JSON.
pub fn moves_of(entry: &Node) -> Value {
    let mut out = serde_json::Map::new();
    for key in MOVES {
        if let Some(n) = entry.get(key) {
            out.insert(key.to_string(), canonical(n.to_json()));
        }
    }
    Value::Object(out)
}

/// `value` with every object's keys sorted, at every depth.
pub fn canonical(value: Value) -> Value {
    match value {
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = m.into_iter().map(|(k, v)| (k, canonical(v))).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: copying the entry's keys in the order written
    /// (dropping the sort) fails the key-order assertion.
    #[test]
    fn an_entry_is_copied_as_its_moves_with_its_keys_sorted() {
        let entry = pact_doc::parse_yaml(
            "dispatch: sequential-forward\nsource: the manual\ncopy: {to-request: /b, from-response: /a}\nproducer-request:\n  set: {/z: {literal: 1}, /a: {literal: 2}}\n",
            camino::Utf8Path::new("e.yaml"),
        )
        .unwrap();
        let v = moves_of(&entry);
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"copy":{"from-response":"/a","to-request":"/b"},"producer-request":{"set":{"/a":{"literal":2},"/z":{"literal":1}}}}"#
        );
        assert!(v.get("source").is_none() && v.get("dispatch").is_none());
    }
}
