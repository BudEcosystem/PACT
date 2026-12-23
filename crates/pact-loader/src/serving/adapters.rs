//! **adapters** — adapters (docs/101 §4.11g): a pool's `adapters.loaded`
//! loads catalogue rows that are `adapter-of` a model the pool loads, no more
//! of them than the pool's slots, on an engine that can load them.
//!
//! Owner: slice S3 (phases 3-4).
//!
//! An adapter is a model row of its own, whose `adapter-of:` names the model
//! it adapts; it is served by loading it onto a pool of its base. How many
//! fit at once and how large one may be are **neutral settings** of the pool,
//! `adapters.slots` and `adapters.rank-at-most`, which the engine record maps
//! to its own flags like any other setting (one writer of one flag, as
//! batching was decided in phase 2) — not fields of `adapters:`. Loading and
//! unloading one while serving are the verbs `adapters.load` and
//! `adapters.unload`; a change of `adapters.loaded` is of class E
//! (`spec/serving-change.yaml` `classes:`), which the diff reads from there.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/an-adapter-of-another-model` | an `adapters.loaded.<a>.model` is not a catalogue row whose `adapter-of:` is one of the pool's `models` |
//! | `serving/more-adapters-than-slots` | a pool loads more adapters than its `adapters.slots` setting, when the pool writes one |
//! | `serving/an-engine-that-cannot` | a pool writes `adapters:` and its engine (with its plugins, under the pool's key) does not list the settings `adapters.slots` and `adapters.rank-at-most` and the verbs `adapters.load` and `adapters.unload` |

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

use super::capability;
use super::resolved::tokens;
use super::{Catalogue, Merged, at, decide_on, span_of, text_of, words};

const ANOTHER: &str = "serving/an-adapter-of-another-model";
const SLOTS: &str = "serving/more-adapters-than-slots";
const CANNOT: &str = "serving/an-engine-that-cannot";

/// The neutral settings a pool with adapters is sized by.
pub const SETTINGS: [&str; 2] = ["adapters.slots", "adapters.rank-at-most"];

/// The verbs that load and unload one adapter while serving.
pub const VERBS: [&str; 2] = ["adapters.load", "adapters.unload"];

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for m in merged {
        for (pool, node) in m.node.get("pools").and_then(Node::as_map).into_iter().flatten() {
            if node.node.get("adapters").is_some() {
                one_pool(cat, m, pool, &node.node, diags);
            }
        }
    }
}

fn one_pool(cat: &Catalogue, m: &Merged, pool: &str, node: &Node, diags: &mut Diagnostics) {
    let models = words(node.get("models"));
    let loaded = at(node, "adapters.loaded").and_then(Node::as_map);
    for (name, entry) in loaded.into_iter().flatten() {
        let Some(model) = entry.node.get("model").and_then(text_of) else {
            continue;
        };
        let span = span_of(&entry.node, "model").unwrap_or_else(|| entry.key_span.clone());
        let adapts = cat.model(&model).and_then(|r| r.get("adapter-of")).and_then(text_of);
        if adapts.as_ref().is_some_and(|base| models.contains(base)) {
            continue;
        }
        let what = match &adapts {
            Some(base) => format!("adapts '{base}'"),
            None if cat.model(&model).is_some() => "has no `adapter-of:`, so it is served whole".to_string(),
            None => "has no row in this catalogue to say which model it adapts".to_string(),
        };
        diags.push(Diagnostic::error(
            ANOTHER,
            span,
            format!(
                "Pool '{pool}' of deployment '{}' loads the adapter '{name}' as model '{model}', which {what}; \
                 the pool loads {}. An adapter is loaded on top of the model it was made for, and nowhere else.",
                m.name,
                listing(&models)
            ),
            format!(
                "Name a row whose `adapter-of:` is one of the pool's models, or write `adapter-of: <model>` on the \
                 '{model}' row of catalog.yaml if it was made for one of them."
            ),
        ));
    }
    let count = loaded.map_or(0, |l| l.len());
    if let Some(slots_node) = at(node, "settings.adapters.slots")
        && let Some(slots) = text_of(slots_node).and_then(|s| s.parse::<usize>().ok())
        && count > slots
    {
        let span = span_of(node, "adapters.loaded").unwrap_or_else(|| slots_node.span.clone());
        diags.push(Diagnostic::error(
            SLOTS,
            span,
            format!(
                "Pool '{pool}' of deployment '{}' loads {count} adapters, and its setting `adapters.slots` holds {slots} \
                 at once: the ones past the slots would be loaded and unloaded on every call that names them, or refused.",
                m.name
            ),
            format!("Load at most {slots} adapters on this pool, or raise `adapters.slots` to {count}."),
        ));
    }
    engine_can(cat, m, pool, node, diags);
}

/// `serving/an-engine-that-cannot` for a pool that writes `adapters:`.
fn engine_can(cat: &Catalogue, m: &Merged, pool: &str, node: &Node, diags: &mut Diagnostics) {
    let Some(key) = tokens::capability_key(cat, m, pool) else {
        return;
    };
    let Some(record) = cat.engine(&key.engine) else {
        return;
    };
    let mut missing: Vec<String> = Vec::new();
    for (section, names) in [("settings", &SETTINGS), ("verbs", &VERBS)] {
        for name in names {
            if capability::found_under(cat, &key, section, name).is_none() {
                missing.push(format!("`{section}.{name}`"));
            }
        }
    }
    if missing.is_empty() {
        return;
    }
    let span = span_of(node, "adapters").unwrap_or_else(|| node.span.clone());
    diags.push(decide_on(
        super::Basis::of_record(record),
        Diagnostic::error(
            CANNOT,
            span,
            format!(
                "Pool '{pool}' of deployment '{}' loads adapters, and the record of engine '{}' does not list {}: \
                 nothing says how many it holds, how large one may be, or how one is loaded while serving.",
                m.name,
                key.engine,
                missing.join(", ")
            ),
            format!(
                "Add {} to engines/{}.yaml, each with where it is documented, or serve the adapters on an engine \
                 that lists them.",
                missing.join(", "),
                key.engine
            ),
        ),
    ));
}

fn listing(models: &[String]) -> String {
    if models.is_empty() {
        "no model".to_string()
    } else {
        models.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", ")
    }
}
