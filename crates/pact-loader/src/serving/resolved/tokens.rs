//! The capability key of each pool and every token it uses, resolved under
//! that key (docs/102 §4.5).
//!
//! **The key** is the five parts of docs/102 §4.5, each read from the merged
//! deployment and the records, never from a name:
//!
//! | Part | Read from |
//! |---|---|
//! | engine@build | the pool's `engine:` and that record's `build.version` |
//! | platform@version | the `platform:` of the device class the pool is placed on first ([`super::assign::classes`]) |
//! | device class | that class |
//! | connector | the connector of the first hand-off touching the pool (by name) that has one: its written `protocol: <payload>/<connector>`, else the `hand-off-protocol` entry for its payload every engine at its ends lists (on its record or an installed plugin), at an exposure the site allows, the first by name |
//! | layout | the pool's `unit.parallel`, axis → size |
//!
//! **The tokens** a pool uses, each looked up through
//! [`capability::found_under`] under that key (so a token's `versions:` are
//! held against the build, the platform and the plugins installed under it):
//!
//! | Section | Names |
//! |---|---|
//! | `work-kinds` | the `kind` of every work it `runs` or `can-run` |
//! | `parallel-axes` | the axes of `unit.parallel`, of each `unit.modes.<m>.parallel` and of each member's `parallel` |
//! | `precisions` | `precision.weights`, `.kv`, `.activations` and each of `.parts` |
//! | `settings` | the keys of `settings:` |
//! | `payloads`, `transports`, `hand-off-protocol` | the `carries`, `over` and protocol (written, or the one the records resolve) of every hand-off touching it: from or to it, `within:` it, or from or to a keep whose `home:` it is |
//! | `keeps` | the `kind` of every keep it reads ([`edges::readers_of`]) |
//! | `unit-members` | the keys of `unit.members` |
//!
//! A name nothing lists under the key is left out: the checker has refused
//! it where it is written, and the resolved deployment is built only when
//! nothing its deployment reads is refused.

use std::collections::BTreeSet;

use pact_doc::Node;

use super::{CapabilityKey, PlatformUse, TokenUse};
use crate::serving::capability::{self, Key, Lookup, lookup};
use crate::serving::edges;
use crate::serving::{Basis, Catalogue, Merged, at, text_of, words};

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn pool_node<'a>(merged: &'a Merged, pool: &str) -> Option<&'a Node> {
    merged
        .node
        .get("pools")
        .and_then(Node::as_map)
        .and_then(|m| m.get(pool))
        .map(|e| &e.node)
}

/// The capability key of pool `pool` (see the module notes).
pub fn key(cat: &Catalogue, merged: &Merged, pool: &str) -> CapabilityKey {
    let Some(loose) = capability_key(cat, merged, pool) else {
        return CapabilityKey::default();
    };
    let build = cat
        .engine(&loose.engine)
        .and_then(|e| at(e, "build.version"))
        .and_then(text_of);
    CapabilityKey {
        platform: platform_of(cat, merged, loose.device_class.as_deref()),
        engine: loose.engine,
        build,
        device_class: loose.device_class,
        connector: loose.connector,
        layout: loose.layout,
    }
}

/// The same key in the shape capability lookups take
/// ([`capability::Key`]). The platform part is there only when the class
/// says the platform's version: a range cannot be held against a name alone.
/// `None` for a pool the deployment does not have.
pub fn capability_key(cat: &Catalogue, merged: &Merged, pool: &str) -> Option<Key> {
    let node = pool_node(merged, pool)?;
    let mut key = Key::of_pool(node);
    if let Some(class) = super::assign::classes(cat, merged, pool).into_iter().next() {
        key.device_class = Some(class);
    }
    key.platform = platform_of(cat, merged, key.device_class.as_deref())
        .and_then(|p| p.version.map(|v| (p.name, v)));
    key.connector = connector(cat, merged, pool);
    Some(key)
}

/// The `platform:` of the device class `class` of the deployment's cluster.
pub fn platform_of(cat: &Catalogue, merged: &Merged, class: Option<&str>) -> Option<PlatformUse> {
    let cluster = merged.node.get("cluster").and_then(text_of)?;
    let class = cat.cluster(&cluster)?.get("devices")?.get(class?)?;
    let platform = class.get("platform")?;
    Some(PlatformUse {
        name: text(platform, "name")?,
        version: text(platform, "version"),
    })
}

/// The hand-offs touching pool `pool`, by name: from or to it, `within:` it,
/// or from or to a keep whose `home:` it is. Each with the pools at its ends.
pub(crate) fn hand_offs_of<'a>(merged: &'a Merged, pool: &str) -> Vec<(&'a String, &'a Node, Vec<String>)> {
    let d = &merged.node;
    let pool_of = |end: &str| -> Option<String> {
        if pool_node(merged, end).is_some() {
            return Some(end.to_string());
        }
        let home = d.get("keeps")?.get(end)?.get("home").and_then(text_of)?;
        pool_node(merged, &home).map(|_| home)
    };
    let mut out: Vec<(&String, &Node, Vec<String>)> = Vec::new();
    for (name, h) in edges::hand_offs(d) {
        let mut ends: Vec<String> = [text(h, "from"), text(h, "to"), text(h, "within")]
            .into_iter()
            .flatten()
            .filter_map(|e| pool_of(&e))
            .collect();
        ends.dedup();
        if ends.iter().any(|e| e == pool) {
            out.push((name, h, ends));
        }
    }
    out.sort_by(|a, b| a.0.cmp(b.0));
    out
}

/// The exposures the site profile of the deployment's cluster refuses.
fn refused_exposures(cat: &Catalogue, merged: &Merged) -> Vec<String> {
    merged
        .node
        .get("cluster")
        .and_then(text_of)
        .and_then(|c| cat.cluster(&c))
        .and_then(|c| c.get("profile"))
        .and_then(text_of)
        .and_then(|p| cat.records("profiles", &p))
        .map(|r| words(r.get("refuses-exposure")))
        .unwrap_or_default()
}

/// The `hand-off-protocol` entry a hand-off carrying `payload` between
/// `engines` moves by: written, or else the first entry for the payload that
/// every engine lists at an exposure the site allows, by name: a record's
/// lock holds its keys in no order, so their order decides nothing.
/// `<payload>/<connector>`.
pub(crate) fn protocol_of(cat: &Catalogue, merged: &Merged, h: &Node, payload: &str, engines: &[String]) -> Option<String> {
    if let Some(written) = text(h, "protocol") {
        return Some(if written.contains('/') {
            written
        } else {
            format!("{payload}/{written}")
        });
    }
    let first = engines.first()?;
    let refused = refused_exposures(cat, merged);
    let prefix = format!("{payload}/");
    // The engine's own entries and those of the plugins installed into it
    // (docs/102 §4.5): a plugin may add the connector a hand-off uses.
    let mut candidates: Vec<String> = capability::available(cat, &Key::engine(first), "hand-off-protocol")
        .into_iter()
        .filter(|k| k.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    candidates.retain(|k| {
        engines.iter().all(|e| match lookup(cat, e, "hand-off-protocol", k) {
            Lookup::Listed(t) => !refused.iter().any(|r| r == t.exposure.unwrap_or("stable")),
            Lookup::NotListed | Lookup::NoRecord => false,
        })
    });
    candidates.into_iter().min()
}

/// The engines of the pools in `ends`.
fn engines_of(merged: &Merged, ends: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ends
        .iter()
        .filter_map(|p| pool_node(merged, p).and_then(|n| text(n, "engine")))
        .collect();
    out.dedup();
    out
}

/// The connector part of the key: from the first hand-off touching the pool
/// that names or resolves one.
fn connector(cat: &Catalogue, merged: &Merged, pool: &str) -> Option<String> {
    hand_offs_of(merged, pool).into_iter().find_map(|(_, h, ends)| {
        let payload = text(h, "carries")?;
        let protocol = protocol_of(cat, merged, h, &payload, &engines_of(merged, &ends))?;
        protocol.split_once('/').map(|(_, c)| c.to_string())
    })
}

fn basis_word(b: Basis) -> &'static str {
    match b {
        Basis::Exact => "exact",
        Basis::Inherited => "inherited",
        Basis::Baseline => "baseline",
        Basis::Unsourced => "unsourced",
    }
}

/// Every `(section, name, connector)` pool `pool` uses (see the module notes).
fn uses(cat: &Catalogue, merged: &Merged, pool: &str, node: &Node) -> Vec<(&'static str, String, Option<String>)> {
    let d = &merged.node;
    let mut out: Vec<(&'static str, String, Option<String>)> = Vec::new();
    let mut add = |section: &'static str, name: String, connector: Option<String>| {
        if !name.is_empty() && !out.iter().any(|(s, n, _)| *s == section && *n == name) {
            out.push((section, name, connector));
        }
    };
    let mut works = words(node.get("can-run"));
    works.extend(words(node.get("runs")));
    for w in works {
        if let Some(kind) = at(d, &format!("work.{w}.kind")).and_then(text_of) {
            add("work-kinds", kind, None);
        }
    }
    let unit = node.get("unit");
    let mut layouts: Vec<&Node> = unit.and_then(|u| u.get("parallel")).into_iter().collect();
    for (_, mode) in super::fields::entries(unit.and_then(|u| u.get("modes"))) {
        layouts.extend(mode.get("parallel"));
    }
    for (_, member) in super::fields::entries(unit.and_then(|u| u.get("members"))) {
        layouts.extend(member.get("parallel"));
    }
    for layout in layouts {
        for (axis, _) in super::fields::entries(Some(layout)) {
            add("parallel-axes", axis.clone(), None);
        }
    }
    for field in ["weights", "kv", "activations"] {
        if let Some(p) = at(node, &format!("precision.{field}")).and_then(text_of) {
            add("precisions", p, None);
        }
    }
    for (_, p) in super::fields::entries(at(node, "precision.parts")) {
        if let Some(p) = text_of(p) {
            add("precisions", p, None);
        }
    }
    for (setting, _) in super::fields::entries(node.get("settings")) {
        add("settings", setting.clone(), None);
    }
    for (_, h, ends) in hand_offs_of(merged, pool) {
        let Some(payload) = text(h, "carries") else {
            for t in words(h.get("over")) {
                add("transports", t, None);
            }
            continue;
        };
        let protocol = protocol_of(cat, merged, h, &payload, &engines_of(merged, &ends));
        let connector = protocol
            .as_deref()
            .and_then(|p| p.split_once('/'))
            .map(|(_, c)| c.to_string());
        add("payloads", payload.clone(), connector.clone());
        for t in words(h.get("over")) {
            add("transports", t, connector.clone());
        }
        if let Some(p) = protocol {
            add("hand-off-protocol", p, connector.clone());
        }
    }
    for (k, keep) in super::fields::entries(d.get("keeps")) {
        let reads = edges::readers_of(cat, merged, k).iter().any(|(p, _)| p == pool);
        if reads && let Some(kind) = text(keep, "kind") {
            add("keeps", kind, None);
        }
    }
    for (member, _) in super::fields::entries(unit.and_then(|u| u.get("members"))) {
        add("unit-members", member.clone(), None);
    }
    out
}

/// Every token pool `pool` uses, resolved under its key, sorted by
/// (section, name). A name nothing lists under the key is left out.
pub fn tokens(cat: &Catalogue, merged: &Merged, pool: &str) -> Vec<TokenUse> {
    let (Some(node), Some(key)) = (pool_node(merged, pool), capability_key(cat, merged, pool)) else {
        return Vec::new();
    };
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut out = Vec::new();
    for (section, name, connector) in uses(cat, merged, pool, node) {
        let key = match connector {
            Some(c) => key.clone().with_connector(Some(&c)),
            None => key.clone(),
        };
        let Some(found) = capability::found_under(cat, &key, section, &name) else {
            continue;
        };
        if !seen.insert((section.to_string(), found.name.to_string())) {
            continue;
        }
        out.push(TokenUse {
            section: section.to_string(),
            name: found.name.to_string(),
            plugin: found.plugin.map(str::to_string),
            basis: basis_word(found.token.basis).to_string(),
            exposure: found.token.exposure.unwrap_or("stable").to_string(),
            source: found
                .token
                .node
                .get("source")
                .and_then(text_of)
                .unwrap_or_else(|| "unknown".to_string()),
        });
    }
    out.sort_by(|a, b| (&a.section, &a.name).cmp(&(&b.section, &b.name)));
    out
}
