//! **A policy rule written in a runtime's own words** (P26).
//!
//! A rule that writes `name:`, `patterns:`, `detects:`, `runs-at:`, `priority:`
//! or `enabled:` — or sits on `allow:` or `hide-values:` — is one a runtime
//! builds from its own editor: it names its calls with `patterns:` (the
//! runtime's tool names) or `detects:` (things it looks for), and who is asked
//! comes from the agent's `policy-settings.<policy>.asks`, not from the rule. A
//! rule that writes none of them is the master shape, and keeps master's three
//! required lines. The schema holds each line to its type and cannot hold one
//! line to another, so those pairings are held here.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `schema/missing-field` | a rule in the master shape leaves out `when:` or `because:`, or an `ask-a-person:` / `tell-a-person:` one leaves out `question:` |
//! | `loader/a-rule-that-checks-nothing` | a rule in a runtime's words writes none of `when:`, `patterns:` and `detects:` |
//! | `loader/patterns-outside-a-call` | `patterns:` on a rule whose `runs-at:` names no `tool-call` or `tool-result` |
//! | `loader/detects-with-no-moment` | a rule that only `detects:` writes no `runs-at:` |
//! | `loader/a-question-on-a-runtime-rule` | `question:` on a rule in a runtime's words |
//! | `loader/two-rules-one-name` | two rules of one policy share a `name:` |
//! | `loader/not-a-detector` | a `detects:` entry is neither a thing PACT recognises nor a `detectors:` entry |
//! | `loader/the-caller-with-company` | `the-caller-by-voice` shares `asked-of:` with anyone, or more than one answer is asked for |
//! | `loader/a-caller-with-no-voice` | an agent with no `voice:` names a question asked of `the-caller-by-voice` |

use std::collections::BTreeMap;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use crate::approvals::{ALLOW, ASK, HIDE, TELL};

/// The lines only a rule in a runtime's own words writes.
const RUNTIME_WORDS: [&str; 6] = [
    "name", "patterns", "detects", "runs-at", "priority", "enabled",
];

/// The things PACT recognises by itself, the same list as the sentence
/// vocabulary's `<a thing>` hole in `spec/schema.yaml`.
const THINGS: [&str; 5] = [
    "card number",
    "bank account",
    "email address",
    "phone number",
    "social security number",
];

/// The moments a call has a name at.
const CALL_MOMENTS: [&str; 2] = ["tool-call", "tool-result"];

/// Whether a rule on `list` is written in a runtime's own words.
pub fn in_runtime_words(list: &str, rule: &Node) -> bool {
    list == ALLOW || list == HIDE || RUNTIME_WORDS.iter().any(|w| rule.get(w).is_some())
}

fn key_span(node: &Node, field: &str) -> Span {
    node.as_map()
        .and_then(|m| m.get(field))
        .map(|e| e.key_span.clone())
        .unwrap_or_else(|| node.span.start_of_block())
}

fn strings(node: Option<&Node>) -> Vec<String> {
    node.and_then(Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(Node::as_str)
        .map(|s| s.trim().to_string())
        .collect()
}

/// Every check above, over the loaded document.
pub fn check(document: &Node, diags: &mut Diagnostics) {
    let detectors = document.get("detectors").and_then(Node::as_map);
    for (policy, entry) in document
        .get("policies")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let mut names: BTreeMap<String, Span> = BTreeMap::new();
        for (list, rule) in crate::approvals::call_rules(&entry.node) {
            if rule.as_map().is_none() {
                continue;
            }
            if !in_runtime_words(list, rule) {
                master_shape(policy, list, rule, diags);
                continue;
            }
            let patterns = rule.get("patterns").is_some();
            let detects = strings(rule.get("detects"));
            let when = rule.get("when").is_some();
            let runs_at = rule.get("runs-at").map(|_| strings(rule.get("runs-at")));
            if !patterns && detects.is_empty() && !when {
                diags.push(Diagnostic::error(
                    "loader/a-rule-that-checks-nothing",
                    rule.span.start_of_block(),
                    format!(
                        "A `{list}:` rule of '{policy}' names no call and nothing to look for, so it \
                         would match nothing."
                    ),
                    "Add `patterns:` (the tool names it is about) or `detects:` (the things it looks \
                     for)."
                        .to_string(),
                ));
            }
            if patterns
                && let Some(at) = &runs_at
                && !at.iter().any(|m| CALL_MOMENTS.contains(&m.as_str()))
            {
                diags.push(Diagnostic::error(
                    "loader/patterns-outside-a-call",
                    key_span(rule, "patterns"),
                    format!(
                        "A `{list}:` rule of '{policy}' names calls with `patterns:` and runs at {} \
                         only, where no call has a name — the patterns would match nothing.",
                        at.join(", ")
                    ),
                    "Add `tool-call` or `tool-result` to `runs-at:`, or move the patterns to a rule \
                     of their own."
                        .to_string(),
                ));
            }
            if !patterns && !when && !detects.is_empty() && runs_at.is_none() {
                diags.push(Diagnostic::error(
                    "loader/detects-with-no-moment",
                    key_span(rule, "detects"),
                    format!(
                        "A `{list}:` rule of '{policy}' looks for things and says no moment to look \
                         at, and with no call named there is no moment to assume."
                    ),
                    "Write `runs-at:` — for example `[model-input, model-output]`.".to_string(),
                ));
            }
            if rule.get("question").is_some() {
                diags.push(Diagnostic::error(
                    "loader/a-question-on-a-runtime-rule",
                    key_span(rule, "question"),
                    format!(
                        "A `{list}:` rule of '{policy}' is written in a runtime's words and names a \
                         `question:` — who is asked comes from each agent's `policy-settings`, so \
                         two places would say it."
                    ),
                    format!(
                        "Delete `question:` and write `asks: <question>` under `policy-settings: \
                         {policy}:` on the agents this policy covers."
                    ),
                ));
            }
            for thing in &detects {
                let known = THINGS.contains(&thing.as_str())
                    || detectors.is_some_and(|d| d.get(thing.as_str()).is_some());
                if !known {
                    diags.push(Diagnostic::error(
                        "loader/not-a-detector",
                        key_span(rule, "detects"),
                        format!(
                            "A `{list}:` rule of '{policy}' looks for '{thing}', which is neither a \
                             thing PACT recognises nor a `detectors:` entry."
                        ),
                        format!(
                            "Use one of: {} — or add `detectors/{thing}.yaml`.",
                            THINGS.join(", ")
                        ),
                    ));
                }
            }
            if let Some(name) = rule.get("name").and_then(Node::as_str).map(str::trim) {
                let span = key_span(rule, "name");
                if names.contains_key(name) {
                    diags.push(Diagnostic::error(
                        "loader/two-rules-one-name",
                        span,
                        format!("Two rules of '{policy}' are both named '{name}'."),
                        "Give each rule its own `name:`.".to_string(),
                    ));
                } else {
                    names.insert(name.to_string(), span);
                }
            }
        }
    }
    caller_by_voice(document, diags);
}

/// Master's required lines, on a rule that writes none of a runtime's words.
fn master_shape(policy: &str, list: &str, rule: &Node, diags: &mut Diagnostics) {
    let mut needed = vec!["when", "because"];
    if list == ASK || list == TELL {
        needed.push("question");
    }
    for field in needed {
        if rule.get(field).is_none() {
            diags.push(Diagnostic::error(
                "schema/missing-field",
                rule.span.start_of_block(),
                format!("A `{list}:` rule of '{policy}' must have a '{field}'."),
                format!(
                    "Add `{field}:` — or write the rule in a runtime's words, with `name:` and \
                     `patterns:` or `detects:`."
                ),
            ));
        }
    }
}

/// `the-caller-by-voice` answers alone, once, and only on a voice call.
fn caller_by_voice(document: &Node, diags: &mut Diagnostics) {
    let questions = document.get("questions").and_then(Node::as_map);
    let mut by_voice: Vec<&str> = Vec::new();
    for (name, entry) in questions.into_iter().flatten() {
        let asked = strings(entry.node.get("asked-of"));
        if !asked.iter().any(|a| a == crate::waits::THE_CALLER_BY_VOICE) {
            continue;
        }
        by_voice.push(name.as_str());
        let more_than_one = entry
            .node
            .get("enough-is")
            .and_then(|n| match &n.value {
                pact_doc::Value::Int(i) => Some(*i),
                pact_doc::Value::Str(s) => s.trim().parse::<i64>().ok(),
                _ => None,
            })
            .is_some_and(|n| n > 1)
            || entry
                .node
                .get("answered-by")
                .and_then(Node::as_str)
                .is_some_and(|a| a.trim() == "everyone" && asked.len() > 1);
        if asked.len() > 1 || more_than_one {
            diags.push(Diagnostic::error(
                "loader/the-caller-with-company",
                key_span(&entry.node, "asked-of"),
                format!(
                    "'{name}' asks `the-caller-by-voice` together with someone else or for more \
                     than one answer — the caller on a voice call answers alone, once."
                ),
                "Ask `the-caller-by-voice` on its own, with one answer.".to_string(),
            ));
        }
    }
    if by_voice.is_empty() {
        return;
    }
    for (agent, entry) in document
        .get("agents")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        if entry.node.get("voice").is_some() {
            continue;
        }
        for (_, setting) in entry
            .node
            .get("policy-settings")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            let Some(asks) = setting.node.get("asks").and_then(Node::as_str) else {
                continue;
            };
            if by_voice.contains(&asks.trim()) {
                diags.push(Diagnostic::error(
                    "loader/a-caller-with-no-voice",
                    key_span(&setting.node, "asks"),
                    format!(
                        "'{agent}' names '{}', asked of `the-caller-by-voice`, and '{agent}' has no \
                         `voice:` — there is no caller to answer.",
                        asks.trim()
                    ),
                    "Give the agent `voice:`, or name a question asked of someone else.".to_string(),
                ));
            }
        }
    }
}
