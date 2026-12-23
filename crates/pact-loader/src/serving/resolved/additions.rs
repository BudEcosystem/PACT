//! What a deployment's other lines add to a pool's launch: which of the
//! engine's readers of answers it uses (`speaks:`), a number format the engine
//! makes of the weights as it loads them (`precision:`), the tiers it keeps
//! state in beyond the device (`keeps.<k>.tiers:`), and the adapters loaded as
//! it starts (`adapters.loaded:`).
//!
//! Each is written only where the engine's record says with which arguments
//! (`parsers.<what>.<name>.arguments`, `parsers.template`,
//! `precisions.<format>.arguments`, `keeps.<kind>.tiers.<medium>.arguments`,
//! `launch.loads-adapter`). A line whose record gives none is in `not_added`,
//! with why, for a renderer to carry, leave out or refuse — never to count as
//! written.

use std::collections::BTreeMap;

use pact_doc::Node;

use super::LaunchAdd;
use super::settings::in_unit;
use crate::serving::capability;
use crate::serving::{Catalogue, Merged, at, edges, text_of, words};

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn entries(node: Option<&Node>) -> impl Iterator<Item = (&String, &Node)> {
    node.and_then(Node::as_map).into_iter().flatten().map(|(k, e)| (k, &e.node))
}

/// Pool `pool`'s additions, in the order they are written to its launch, and
/// the fields that would write one and cannot, with why.
pub fn additions(cat: &Catalogue, merged: &Merged, pool: &str) -> (Vec<LaunchAdd>, BTreeMap<String, String>) {
    let mut adds = Vec::new();
    let mut not: BTreeMap<String, String> = BTreeMap::new();
    let d = &merged.node;
    let Some(p) = at(d, &format!("pools.{pool}")) else {
        return (adds, not);
    };
    let engine = text(p, "engine").unwrap_or_default();
    let record = cat.engine(&engine);
    let key = super::tokens::capability_key(cat, merged, pool);
    let token = |section: &str, name: &str| {
        key.as_ref().and_then(|k| capability::found_under(cat, k, section, name)).map(|f| f.token.node)
    };
    let plain = |field: String, arguments: Vec<String>| LaunchAdd { writes: vec![field], arguments, given: BTreeMap::new() };

    for what in ["tool-calls", "reasoning"] {
        let Some(name) = at(p, &format!("speaks.{what}")).and_then(text_of) else {
            continue;
        };
        let field = format!("pools.{pool}.speaks.{what}");
        let arguments = token(&format!("parsers.{what}"), &name).map(|t| words(t.get("arguments"))).unwrap_or_default();
        if arguments.is_empty() {
            not.insert(field, format!("engine '{engine}' gives no `arguments:` for its reader '{name}'"));
        } else {
            adds.push(plain(field, arguments));
        }
    }
    if let Some(template) = at(p, "speaks.template").and_then(text_of) {
        let field = format!("pools.{pool}.speaks.template");
        let arguments = record.map(|r| words(at(r, "parsers.template"))).unwrap_or_default();
        if arguments.is_empty() {
            not.insert(field, format!("engine '{engine}' says no way to give it a chat template (`parsers.template`)"));
        } else {
            adds.push(LaunchAdd { writes: vec![field], arguments, given: BTreeMap::from([("speaks.template".to_string(), template)]) });
        }
    }

    // A format the published weights are in already needs nothing said.
    let published: Vec<String> = words(p.get("models")).iter().filter_map(|m| text(cat.model(m)?, "checkpoint-precision")).collect();
    for part in ["weights", "kv", "activations"] {
        let Some(format) = at(p, &format!("precision.{part}")).and_then(text_of) else {
            continue;
        };
        let field = format!("pools.{pool}.precision.{part}");
        let arguments = token("precisions", &format).map(|t| words(t.get("arguments"))).unwrap_or_default();
        if part == "weights" && !published.is_empty() && published.iter().all(|f| *f == format) {
            adds.push(plain(field, Vec::new()));
        } else if part != "weights" {
            not.insert(field, format!("engine '{engine}' says how the weights are held as '{format}', not what else is"));
        } else if arguments.is_empty() {
            not.insert(
                field,
                format!("engine '{engine}' gives no `arguments:` for '{format}', and the published weights are not in it"),
            );
        } else {
            adds.push(plain(field, arguments));
        }
    }

    for (name, k) in entries(d.get("keeps")) {
        if !edges::readers_of(cat, merged, name).iter().any(|(reader, _)| reader == pool) {
            continue;
        }
        let kind = text(k, "kind").unwrap_or_default();
        let ways = token("keeps", &kind).and_then(|t| t.get("tiers"));
        for (tier, t) in entries(k.get("tiers")) {
            let base = format!("keeps.{name}.tiers.{tier}");
            let medium = text(t, "medium").unwrap_or_default();
            let (holds, store) = (text(t, "holds"), text(t, "store"));
            let written: Vec<String> = [("medium", !medium.is_empty()), ("holds", holds.is_some()), ("store", store.is_some())]
                .into_iter()
                .filter(|(_, there)| *there)
                .map(|(leaf, _)| format!("{base}.{leaf}"))
                .collect();
            // What the engine keeps on the device it keeps there unasked.
            if medium == "device" {
                continue;
            }
            let way = ways.and_then(|w| w.get(&medium));
            let arguments = words(way.and_then(|w| w.get("arguments")));
            if arguments.is_empty() {
                let why = format!("engine '{engine}' gives no arguments to keep '{kind}' on '{medium}' (`keeps.{kind}.tiers.{medium}`)");
                not.extend(written.into_iter().map(|f| (f, why.clone())));
                continue;
            }
            let mut given = BTreeMap::new();
            if let Some(h) = &holds {
                let h = way.and_then(|w| text(w, "holds-in")).map_or_else(|| h.clone(), |u| in_unit(h, &u));
                given.insert("tier.holds".to_string(), h);
            }
            if let Some(s) = &store {
                given.insert("tier.store".to_string(), s.clone());
            }
            // An argument that names an amount or a store nobody wrote would
            // reach the engine as the words `tier.holds`.
            if let Some(missing) = arguments.iter().find(|a| a.starts_with("tier.") && !given.contains_key(*a)) {
                let why = format!("engine '{engine}' is told `{missing}` of a '{medium}' tier, and tier '{tier}' of '{name}' does not write it");
                not.extend(written.into_iter().map(|f| (f, why.clone())));
                continue;
            }
            let (said, unsaid): (Vec<String>, Vec<String>) = written.into_iter().partition(|f| {
                let leaf = f.rsplit('.').next().unwrap_or_default();
                leaf == "medium" || arguments.iter().any(|a| *a == format!("tier.{leaf}"))
            });
            not.extend(unsaid.into_iter().map(|f| (f, format!("the arguments engine '{engine}' gives for a '{medium}' tier do not say it"))));
            adds.push(LaunchAdd { writes: said, arguments, given });
        }
    }

    let loads = record.map(|r| words(at(r, "launch.loads-adapter"))).unwrap_or_default();
    for (name, a) in entries(at(p, "adapters.loaded")) {
        let model = text(a, "model").unwrap_or_default();
        let field = format!("pools.{pool}.adapters.loaded.{name}.model");
        if loads.is_empty() {
            not.insert(field, format!("engine '{engine}' loads no adapter as it starts (`launch.loads-adapter`)"));
            continue;
        }
        let mut given = BTreeMap::from([("adapter.name".to_string(), name.clone()), ("adapter.model".to_string(), model.clone())]);
        for (fact, v) in entries(cat.model(&model).and_then(|m| m.get("facts"))) {
            if let Some(v) = text_of(v) {
                given.entry(format!("adapter.{fact}")).or_insert(v);
            }
        }
        match loads.iter().find(|x| x.starts_with("adapter.") && !given.contains_key(*x)) {
            Some(missing) => {
                not.insert(field, format!("engine '{engine}' is told `{missing}` of an adapter, and the row of '{model}' records no such fact"));
            }
            None => adds.push(LaunchAdd { writes: vec![field], arguments: loads.clone(), given }),
        }
    }
    (adds, not)
}
