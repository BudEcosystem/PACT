//! **How a rule file is applied to one agent** (P21).
//!
//! A policy and an interceptor say WHAT they hold. How hard (`mode:`), for
//! whose runs (`callers:`), under which conditions (`when:`) and whether a
//! person's yes is remembered (`remember-approval:`) is a fact about the agent
//! they cover, so it is written on the agent: `policy-settings:`, keyed by the
//! rule file's name.
//!
//! `key-names: [policies, interceptors]` holds each key to a file that exists.
//! What it cannot hold is whether that file covers THIS agent, which is a fact
//! about three other lines: the agent's `policy:` (one name or several), its `interceptors:`, and the
//! file's own `applies-to:`. A setting for a rule that does not cover the agent
//! is read by nothing — the rule never runs for it — so it is refused here.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-setting-for-a-rule-that-does-not-cover-it` | a `policy-settings:` key names a policy or an interceptor that is not on the agent's `policy:`, not in its `interceptors:`, and does not say `applies-to: every-agent` |

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

const EVERY_AGENT: &str = "every-agent";

/// Whether the entry `name` of the collection `kind` says `applies-to: every-agent`.
fn covers_every_agent(document: &Node, kind: &str, name: &str) -> bool {
    document
        .get(kind)
        .and_then(|m| m.get(name))
        .and_then(|e| e.get("applies-to"))
        .and_then(Node::as_str)
        .is_some_and(|w| w.trim() == EVERY_AGENT)
}

fn exists(document: &Node, kind: &str, name: &str) -> bool {
    document.get(kind).and_then(|m| m.get(name)).is_some()
}

/// The policies an agent's `policy:` line names, in the order written. A bare
/// name is the one-element list it means (P24).
pub fn named_policies(agent: &Node) -> Vec<String> {
    agent
        .get("policy")
        .map(crate::workflows::list)
        .unwrap_or_default()
        .into_iter()
        .filter_map(Node::as_str)
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// The policies and interceptors that cover `agent`, by name.
pub fn covering(document: &Node, agent: &Node) -> Vec<String> {
    let mut out: Vec<String> = named_policies(agent);
    for i in agent
        .get("interceptors")
        .map(crate::workflows::list)
        .unwrap_or_default()
        .into_iter()
        .filter_map(Node::as_str)
    {
        out.push(i.trim().to_string());
    }
    for kind in ["policies", "interceptors"] {
        for (name, _) in document
            .get(kind)
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            if covers_every_agent(document, kind, name) {
                out.push(name.clone());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Refuse every setting for a rule file that does not cover its agent.
pub fn check(document: &Node, diags: &mut Diagnostics) {
    for (agent, entry) in document
        .get("agents")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let Some(settings) = entry.node.get("policy-settings").and_then(Node::as_map) else {
            continue;
        };
        let covering = covering(document, &entry.node);
        for (name, setting) in settings {
            // A key naming no file at all is `key-names:`'s refusal already.
            if !exists(document, "policies", name) && !exists(document, "interceptors", name) {
                continue;
            }
            if covering.iter().any(|c| c == name) {
                continue;
            }
            let kind = if exists(document, "policies", name) {
                "policy"
            } else {
                "interceptor"
            };
            let fix = if kind == "policy" {
                format!(
                    "Add it to the agent's `policy:` line — `policy: [{name}]` — or say `applies-to: every-agent` in \
                     `policies/{name}.yaml`, or delete the `{name}:` setting."
                )
            } else {
                format!(
                    "List it — `interceptors: [{name}]` — or say `applies-to: every-agent` in \
                     `interceptors/{name}.yaml`, or delete the `{name}:` setting."
                )
            };
            diags.push(Diagnostic::error(
                "loader/a-setting-for-a-rule-that-does-not-cover-it",
                setting.key_span.clone(),
                format!(
                    "'{agent}' says how the {kind} '{name}' is applied to it, and '{name}' does not \
                     cover '{agent}' — so the setting is read by nothing.{}",
                    if covering.is_empty() {
                        String::new()
                    } else {
                        format!(" The rule files that cover it are: {}.", covering.join(", "))
                    }
                ),
                fix,
            ));
        }
    }
}
