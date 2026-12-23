//! **verbs** — the engine agent's verb kernel (docs/102 §6.4): every verb a
//! record lists is a member of the kernel; a change names a verb whose
//! record says what must hold first, what pre-empting it leaves and what the
//! unit does when its lease runs out; and a change says what it costs, or its
//! verb does (docs/101 test 20).
//!
//! Owner: slice S3 (phases 3-4).
//!
//! **The kernel is read, never copied.** The verbs an engine agent can be
//! asked to make are `kernels.verbs` of `spec/kernel.yaml` — its `members`
//! (each with the fixture that needed it) and its `proposed` words, in that
//! order: one list, compiled in with `include_str!` ([`kernel`]). A new verb
//! is a spec release, counted there; `pact_control::agent::VERBS` is held
//! equal to this list by a test of that crate.
//!
//! **Which engine a change is held to** is the rule `records.rs` uses for
//! `changes[].does`: the pool its `writes:` names (`pools.<p>.…` or
//! `replicas.pools.<p>.…`), else every pool. A verb the engine (with its
//! installed plugins) does not list is that module's
//! `serving/an-engine-that-cannot`, and nothing here; a verb it lists is
//! looked up under the pool's capability key, and its token is what the two
//! change rules below read. A token from a `record-basis: baseline` record
//! decides nothing: what it would refuse arrives as a note
//! ([`super::decide_on`]).
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-verb-outside-the-kernel` | an engine record's `verbs:` key, or an engine plugin's `tokens.verbs:` key, is not a word of the verb kernel |
//! | `serving/a-verb-with-unsaid-semantics` | a change names a verb whose token leaves out `needs-first`, `if-pre-empted` or `on-lease-expiry`, or whose `call:` leaves out a field its shape needs (`method` and `path` for `http`; those and `status-pointer`, `until-value` for `http-then-poll`; `file` and `reload-path` for `file-replace-then-reload`; `signal` for `signal`) — it is refused as a change target. `reversible` left out reads as `no` and is not refused |
//! | `serving/a-change-with-no-cost` | a change writes no `costs:` and the token of the verb it names has none either |

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

use super::capability::{self, Found};
use super::resolved::tokens;
use super::{Catalogue, Merged, decide_on, span_of, text_of, words};

const OUTSIDE: &str = "serving/a-verb-outside-the-kernel";
const UNSAID: &str = "serving/a-verb-with-unsaid-semantics";
const NO_COST: &str = "serving/a-change-with-no-cost";

/// `spec/kernel.yaml`, compiled in: the verb kernel is read from it, never
/// from a list written in Rust.
pub const SPEC_KERNEL: &str = include_str!("../../../../spec/kernel.yaml");

/// The fields of a verb token that say what holds around the call, each of
/// which a change target must have (docs/102 §6.4). `reversible` is not
/// among them: left out, it reads as `no`.
pub const SEMANTICS: [&str; 3] = ["needs-first", "if-pre-empted", "on-lease-expiry"];

/// The verb kernel: `kernels.verbs.members` of `spec/kernel.yaml`, then its
/// `proposed` words, in the file's order. Empty only if the compiled-in file
/// does not read, which a unit test rules out.
pub fn kernel() -> Vec<String> {
    let Ok(doc) = pact_doc::parse_yaml(SPEC_KERNEL, camino::Utf8Path::new("spec/kernel.yaml")) else {
        return Vec::new();
    };
    let Some(verbs) = doc.get("kernels").and_then(|k| k.get("verbs")) else {
        return Vec::new();
    };
    let mut out: Vec<String> = verbs
        .get("members")
        .and_then(Node::as_map)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    for w in words(verbs.get("proposed")) {
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let kernel = kernel();
    outside_the_kernel(cat, &kernel, diags);
    for m in merged {
        changes(cat, m, diags);
    }
}

/// `serving/a-verb-outside-the-kernel`, over every engine record and every
/// engine plugin's tokens.
fn outside_the_kernel(cat: &Catalogue, kernel: &[String], diags: &mut Diagnostics) {
    let listed = kernel.join(", ");
    let mut records: Vec<(String, &Node)> = Vec::new();
    for (name, e) in cat.engines().into_iter().flatten() {
        if let Some(v) = e.node.get("verbs") {
            records.push((format!("engine '{name}'"), v));
        }
    }
    for (name, e) in cat.subject("engine-plugins").into_iter().flatten() {
        if let Some(v) = e.node.get("tokens").and_then(|t| t.get("verbs")) {
            records.push((format!("engine plugin '{name}'"), v));
        }
    }
    for (whose, verbs) in records {
        for (verb, entry) in verbs.as_map().into_iter().flatten() {
            if kernel.iter().any(|k| k == verb) {
                continue;
            }
            diags.push(Diagnostic::error(
                OUTSIDE,
                entry.key_span.clone(),
                format!(
                    "The record of {whose} lists the verb '{verb}', which is not in the engine agent's verb kernel: \
                     nothing would know how to ask for it, what must hold first, or what stopping it halfway leaves."
                ),
                format!(
                    "Name it with a verb of the kernel ({listed}), as `spec/kernel.yaml` lists them under `kernels.verbs`; \
                     a new verb is a release of the specification, not a line of a record."
                ),
            ));
        }
    }
}

/// The pools a change is held to: the one its `writes:` names, else every
/// pool (as `records.rs` holds `changes[].does`).
fn pools_touched(deployment: &Node, change: &Node) -> Vec<String> {
    let pools = deployment.get("pools").and_then(Node::as_map);
    let writes = change.get("writes").and_then(text_of).unwrap_or_default();
    let segments: Vec<&str> = writes.split('.').collect();
    let named = match segments.as_slice() {
        ["pools", p, ..] | ["replicas", "pools", p, ..] => Some((*p).to_string()),
        _ => None,
    }
    .filter(|p| pools.is_some_and(|m| m.contains_key(p)));
    match named {
        Some(p) => vec![p],
        None => pools.into_iter().flatten().map(|(p, _)| p.clone()).collect(),
    }
}

/// The verb token `verb` of the engine pool `pool` runs, under the pool's
/// capability key (its plugins included), with the engine's name.
pub fn token_of<'a>(cat: &Catalogue<'a>, merged: &Merged, pool: &str, verb: &str) -> Option<(String, Found<'a>)> {
    let key = tokens::capability_key(cat, merged, pool)?;
    let found = capability::found_under(cat, &key, "verbs", verb)?;
    Some((key.engine, found))
}

/// The fields a call of each shape of the call-shape kernel needs
/// (`spec/kernel.yaml` `kernels.call-shapes`): what the engine agent cannot
/// make the call without.
pub fn call_needs(shape: &str) -> &'static [&'static str] {
    match shape {
        "http" => &["method", "path"],
        "http-then-poll" => &["method", "path", "status-pointer", "until-value"],
        "file-replace-then-reload" => &["file", "reload-path"],
        "signal" => &["signal"],
        _ => &[],
    }
}

/// The fields of [`SEMANTICS`] a verb token leaves out, then each field its
/// `call:` leaves out that its shape needs ([`call_needs`]), as
/// `call.<field>`.
pub fn unsaid(token: &Node) -> Vec<String> {
    let mut out: Vec<String> = SEMANTICS
        .iter()
        .filter(|f| token.get(f).is_none())
        .map(|f| (*f).to_string())
        .collect();
    if let Some(call) = token.get("call") {
        let shape = call.get("shape").and_then(text_of).unwrap_or_default();
        for f in call_needs(&shape) {
            if call.get(f).and_then(text_of).is_none_or(|t| t.is_empty()) {
                out.push(format!("call.{f}"));
            }
        }
    }
    out
}

fn has_costs(node: &Node) -> bool {
    node.get("costs").and_then(Node::as_map).is_some_and(|m| !m.is_empty())
}

/// `serving/a-verb-with-unsaid-semantics` and `serving/a-change-with-no-cost`
/// over the changes of one merged deployment.
fn changes(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let list = m.node.get("changes").and_then(Node::as_list).unwrap_or_default();
    for change in list {
        let (Some(verb), Some(span)) = (change.get("does").and_then(text_of), span_of(change, "does")) else {
            continue;
        };
        // One report per change and record: two pools of one engine name
        // the same token.
        let mut seen: BTreeSet<(String, Option<String>)> = BTreeSet::new();
        for pool in pools_touched(&m.node, change) {
            let Some((engine, found)) = token_of(cat, m, &pool, &verb) else {
                continue;
            };
            if !seen.insert((engine.clone(), found.plugin.map(str::to_string))) {
                continue;
            }
            let whose = match found.plugin {
                Some(p) => format!("the engine plugin '{p}' (installed into engine '{engine}')"),
                None => format!("engine '{engine}'"),
            };
            let missing = unsaid(found.token.node);
            if !missing.is_empty() {
                let said = missing.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ");
                diags.push(decide_on(
                    found.token.basis,
                    Diagnostic::error(
                        UNSAID,
                        span.clone(),
                        format!(
                            "The change `does: {verb}` (pool '{pool}' of deployment '{}') names a verb whose record, \
                             {whose}, does not say {said}: nothing can plan the call without knowing how it is made, \
                             what must hold before it, what stopping it halfway leaves, and what the unit does when its \
                             lease runs out.",
                            m.name
                        ),
                        format!(
                            "Add {said} to `verbs.{verb}` in the record of {whose}, each read from the engine's own \
                             documentation (`needs-first: []` when nothing need hold), or name another verb."
                        ),
                    ),
                ));
            }
            if !has_costs(change) && !has_costs(found.token.node) {
                diags.push(decide_on(
                    found.token.basis,
                    Diagnostic::error(
                        NO_COST,
                        span.clone(),
                        format!(
                            "The change `does: {verb}` (pool '{pool}' of deployment '{}') says nothing of what it costs, \
                             and neither does `verbs.{verb}` in the record of {whose}: a change whose price is unknown \
                             cannot be weighed against not making it.",
                            m.name
                        ),
                        format!(
                            "Write `costs:` on the change — each figure with `value:` and `provenance: {{source: …}}` — \
                             or add `costs:` to `verbs.{verb}` in the record of {whose}."
                        ),
                    ),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel reads from the compiled-in `spec/kernel.yaml`: its members
    /// first, then its proposed words, each once.
    ///
    /// Mutation, measured: reading only `members` drops `adapters.load` (a
    /// proposed word) and fails this test.
    #[test]
    fn the_verb_kernel_is_read_from_the_kernel_table() {
        let k = kernel();
        assert!(k.iter().any(|v| v == "drain"));
        assert!(k.iter().any(|v| v == "adapters.load"));
        let mut d = k.clone();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), k.len());
        assert_eq!(k.first().map(String::as_str), Some("drain"));
    }
}
