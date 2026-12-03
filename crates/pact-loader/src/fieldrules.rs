//! **A rule about one line, and a rule about what an agent is sent** (P24).
//!
//! `about:` narrows a rule to one line of what it reads — `email`, or
//! `address.postcode` for a part of a named shape. It means something only
//! where the thing read has named lines: an agent's answer, held to
//! `answers-with:` by `checked-by:`, and what an agent is sent, held to
//! `accepts:` and `run-inputs:` by `checks-what-it-is-sent:`. The suite's rules,
//! a case's `must-also:` and a stage's `checked-by:` read an answer that names
//! no lines this file can see, so a rule there about one is about nothing.
//!
//! What an agent is sent is checked before any work starts, so a rule there
//! that reads what the work did — which tools were called, what they returned —
//! has nothing to read.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-rule-about-a-line-it-does-not-have` | `about:` on an agent's `checked-by:` names no line of its `answers-with:`, or on its `checks-what-it-is-sent:` no line of its `accepts:` or `run-inputs:` |
//! | `loader/about-a-line-nothing-names` | `about:` on a rule in `evals:`, a case's `must-also:` or a stage's `checked-by:` |
//! | `loader/an-input-rule-about-what-has-not-happened` | a rule in `checks-what-it-is-sent:` says `must-call-before:` or `library:` |

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::{Map, Node};

const ABOUT: &str = "about";
/// What an agent with no `accepts:` is sent (the schema's own reading).
const MESSAGE: &str = "message";
/// The rule shapes that read what the work did.
const AFTER_THE_WORK: [&str; 2] = ["must-call-before", "library"];

fn rules(node: Option<&Node>) -> Vec<&Node> {
    node.map(crate::workflows::list).unwrap_or_default()
}

/// The shape named by an answer-shape line, with `, optional` and `list of`
/// taken off.
fn shape_named(line: &str) -> &str {
    let line = line.trim();
    let line = line.strip_suffix(", optional").unwrap_or(line).trim();
    line.strip_prefix("list of ").unwrap_or(line).trim()
}

/// Whether `about` is a line of one of `blocks`, or a part of a named shape one
/// of them has.
fn has(document: &Node, blocks: &[&Map], about: &str) -> bool {
    let mut parts = about.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    blocks.iter().any(|block| {
        let Some(mut at) = block.get(first) else {
            return false;
        };
        for part in parts.clone() {
            let Some(next) = at
                .node
                .as_str()
                .map(shape_named)
                .and_then(|n| document.get("shapes")?.get(n)?.as_map())
                .and_then(|m| m.get(part))
            else {
                return false;
            };
            at = next;
        }
        true
    })
}

fn about_lines(
    document: &Node,
    agent: &str,
    held: &str,
    reads: &str,
    blocks: &[&Map],
    rule: &Node,
    diags: &mut Diagnostics,
) {
    let Some(about) = rule.as_map().and_then(|m| m.get(ABOUT)) else {
        return;
    };
    let Some(said) = about.node.as_str().map(str::trim) else {
        return;
    };
    if has(document, blocks, said) {
        return;
    }
    let lines: Vec<String> = blocks
        .iter()
        .flat_map(|b| b.keys().map(|k| format!("`{k}`")))
        .collect();
    diags.push(Diagnostic::error(
        "loader/a-rule-about-a-line-it-does-not-have",
        about.key_span.clone().merge(&about.node.span),
        format!(
            "A rule in '{agent}''s `{held}:` is about '{said}', and {reads} has no such line, so \
             the rule reads nothing."
        ),
        if lines.is_empty() {
            "Take `about:` out, and the rule reads the whole of it.".to_string()
        } else {
            format!(
                "Name one of its lines — {} — or take `about:` out to read the whole of it.",
                lines.join(", ")
            )
        },
    ));
}

fn nothing_names(where_: &str, rule: &Node, diags: &mut Diagnostics) {
    let Some(about) = rule.as_map().and_then(|m| m.get(ABOUT)) else {
        return;
    };
    diags.push(Diagnostic::error(
        "loader/about-a-line-nothing-names",
        about.key_span.clone().merge(&about.node.span),
        format!(
            "A rule in {where_} is about one line, and what it reads has no lines named here: \
             only an agent's own `checked-by:` and `checks-what-it-is-sent:` name them, by its \
             `answers-with:`, `accepts:` and `run-inputs:`."
        ),
        "Take `about:` out, or move the rule to the agent's `checked-by:`.",
    ));
}

pub fn check(document: &Node, diags: &mut Diagnostics) {
    for (agent, entry) in document
        .get("agents")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let a = &entry.node;
        let answers: Vec<&Map> = a
            .get("answers-with")
            .and_then(Node::as_map)
            .into_iter()
            .collect();
        for rule in rules(a.get("checked-by")) {
            about_lines(
                document,
                agent,
                "checked-by",
                "its answer",
                &answers,
                rule,
                diags,
            );
        }
        let sent: Vec<&Map> = ["accepts", "run-inputs"]
            .into_iter()
            .filter_map(|block| a.get(block).and_then(Node::as_map))
            .collect();
        for rule in rules(a.get("checks-what-it-is-sent")) {
            let the_message = a.get("accepts").is_none()
                && rule.get(ABOUT).and_then(Node::as_str).map(str::trim) == Some(MESSAGE);
            if !the_message {
                about_lines(
                    document,
                    agent,
                    "checks-what-it-is-sent",
                    "what it is sent",
                    &sent,
                    rule,
                    diags,
                );
            }
            for shape in AFTER_THE_WORK {
                let Some(line) = rule.as_map().and_then(|m| m.get(shape)) else {
                    continue;
                };
                diags.push(Diagnostic::error(
                    "loader/an-input-rule-about-what-has-not-happened",
                    line.key_span.clone(),
                    format!(
                        "'{agent}' checks what it is sent with `{shape}:`, which reads what the \
                         work did — and what it is sent is checked before any work starts."
                    ),
                    "Move the rule to `checked-by:`, which reads the answer once the work is \
                     done.",
                ));
            }
        }
    }
    let evals = document.get("evals");
    for rule in rules(evals.and_then(|e| e.get("rules"))) {
        nothing_names("`evals:`", rule, diags);
    }
    for (case, entry) in evals
        .and_then(|e| e.get("cases"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        for rule in rules(entry.node.get("must-also")) {
            nothing_names(&format!("the case '{case}''s `must-also:`"), rule, diags);
        }
    }
    for (_, flow) in document
        .get("workflows")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        for (stage, node) in crate::waits::every_stage(&flow.node) {
            for rule in rules(node.get("checked-by")) {
                nothing_names(&format!("the stage '{stage}''s `checked-by:`"), rule, diags);
            }
        }
    }
}
