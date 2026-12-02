//! **A setting the pinned model would throw away** (96 §B5).
//!
//! `settings:` is one closed list with one meaning per key on every provider —
//! and not every model takes every key. In the code this repository pins
//! (Pydantic AI 2.54), OpenAI's chat models are never sent `top_k`, drop
//! `temperature`, `top_p` and the two penalties while they reason, and
//! Anthropic's newest models drop `temperature`, `top_p` and `top_k` always.
//! Each drop is a Python `UserWarning` and nothing more, so `model: gpt-5.5`
//! with `temperature: 0.2` loaded clean and ran at the model's own default —
//! GPT-5.5 reasons unless told not to, so the line never reached it.
//!
//! What each model ignores is a figure on its catalogue row
//! (`model-can.ignores`, `ignores-while-thinking`, `thinks-unless-told`), read
//! here and nowhere else. A row that says nothing is not judged: an unrecorded
//! figure is unknown, never "takes everything" or "takes nothing" (Y12).
//!
//! Every model a line can reach is held: each of a fallback list (any may be
//! the one that answers), `model-for-checking:`, and the catalogue's default
//! for an agent that pins none.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-setting-the-model-ignores` | a key the model's row says it never takes |
//! | `loader/a-setting-ignored-while-it-thinks` | a key the row says it drops while thinking, on an agent whose model thinks — `thinking:` any word but `none`, or not written on a model that thinks unless told |
//!
//! And three lines that are read against the lines beside them (P24), whatever
//! the model:
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-thinking-budget-with-no-thinking` | `thinking-at-most:` beside `thinking: none`; with no `thinking:` at all, `needs-also:` says so |
//! | `loader/thinking-that-leaves-no-room-to-answer` *(warning)* | `thinking-at-most:` is `max-tokens:` or more, and the thinking comes out of it |
//! | `loader/a-call-allowed-longer-than-its-run` *(warning)* | `call-times-out-after:` is longer than `limits.runs-for-at-most:`, or `finishes-within:` where that is not written |

use crate::modelkinds::{self, Row};
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};
use pact_schema::Ty;
use pact_schema::coerce::{self, Coerced};
use std::collections::BTreeMap;

pub fn check(document: &Node, builtin: &str, diags: &mut Diagnostics) {
    let Some(agents) = document.get("agents").and_then(Node::as_map) else {
        return;
    };
    let rows = modelkinds::catalogue(builtin, document);
    let default = document
        .get("models")
        .and_then(|m| m.get("default"))
        .and_then(Node::as_str)
        .map(str::to_string)
        .or_else(|| {
            pact_doc::parse_yaml(builtin, camino::Utf8Path::new("models/catalog.yaml"))
                .ok()
                .and_then(|c| c.get("default").and_then(Node::as_str).map(str::to_string))
        });
    for (agent, entry) in agents {
        let Some(settings) = entry.node.get("settings").and_then(Node::as_map) else {
            continue;
        };
        budgets(agent, &entry.node, settings, diags);
        let mut models: Vec<String> = entry
            .node
            .get("model")
            .map(crate::pins::id_words)
            .into_iter()
            .flatten()
            .map(str::to_string)
            .collect();
        if models.is_empty() {
            models.extend(default.clone());
        }
        if let Some(checker) = entry.node.get("model-for-checking").and_then(Node::as_str) {
            models.push(checker.trim().to_string());
        }
        let thinking = settings
            .get("thinking")
            .and_then(|e| e.node.as_str())
            .map(str::trim);
        for model in &models {
            let Some(row) = rows.get(model) else { continue };
            let thinks = match thinking {
                Some("none") => false,
                Some(_) => true,
                None => row.thinks_unless_told,
            };
            for (key, line) in settings {
                let at = line.key_span.clone().merge(&line.node.span);
                if row.ignores.iter().any(|k| k == key) {
                    diags.push(ignored(agent, key, model, &rows, at, false));
                } else if thinks && row.ignores_while_thinking.iter().any(|k| k == key) {
                    diags.push(ignored(agent, key, model, &rows, at, true));
                }
            }
        }
    }
}

fn at(line: &pact_doc::Entry) -> Span {
    line.key_span.clone().merge(&line.node.span)
}

/// `thinking-at-most:` and `call-times-out-after:`, each against the line it
/// is a part of.
fn budgets(agent: &str, node: &Node, settings: &Map, diags: &mut Diagnostics) {
    if let Some(budget) = settings.get("thinking-at-most") {
        let thinking = settings
            .get("thinking")
            .and_then(|e| e.node.as_str())
            .map(str::trim);
        if thinking == Some("none") {
            diags.push(Diagnostic::error(
                "loader/a-thinking-budget-with-no-thinking",
                at(budget),
                format!(
                    "`{agent}` says how much it may think, and `thinking: none` says it does not \
                     think at all — so `thinking-at-most:` is read by nothing."
                ),
                "Take `thinking-at-most:` out, or say how hard it thinks — `thinking: low`.",
            ));
        }
        let most = match coerce::check(&budget.node, &Ty::Size) {
            Some(Coerced::Size(n)) => Some(n),
            _ => None,
        };
        let answer = settings
            .get("max-tokens")
            .and_then(|e| match coerce::check(&e.node, &Ty::Integer) {
                Some(Coerced::Integer(n)) => u64::try_from(n).ok(),
                _ => None,
            });
        if thinking != Some("none")
            && let (Some(most), Some(answer)) = (most, answer)
            && most >= answer
        {
            diags.push(Diagnostic::warning(
                "loader/thinking-that-leaves-no-room-to-answer",
                at(budget),
                format!(
                    "`{agent}` may think for {most} and answer in {answer} at most, its thinking \
                     included — so a run that thinks as much as it may has nothing left to \
                     answer with."
                ),
                format!(
                    "Make `thinking-at-most:` smaller than {answer}, or `max-tokens:` larger \
                     than {most}."
                ),
            ));
        }
    }
    let Some(call) = settings.get("call-times-out-after") else {
        return;
    };
    let Some(Coerced::Duration(call_ms)) = coerce::check(&call.node, &Ty::Duration) else {
        return;
    };
    let limits = node.get("limits");
    let Some((line, run_ms)) = ["runs-for-at-most", "finishes-within"]
        .into_iter()
        .find_map(|line| {
            let written = limits?.get(line)?;
            match coerce::check(written, &Ty::Duration) {
                Some(Coerced::Duration(ms)) => Some((line, ms)),
                _ => None,
            }
        })
    else {
        return;
    };
    if call_ms > run_ms {
        diags.push(Diagnostic::warning(
            "loader/a-call-allowed-longer-than-its-run",
            at(call),
            format!(
                "`{agent}` lets one call to its model take longer than `limits.{line}:` lets the \
                 whole run take, so the run is stopped before that call has failed."
            ),
            format!(
                "Make `call-times-out-after:` shorter than `{line}:`, or take it out and let the \
                 run's limit stop it."
            ),
        ));
    }
}

fn ignored(
    agent: &str,
    key: &str,
    model: &str,
    rows: &BTreeMap<String, Row>,
    at: Span,
    while_thinking: bool,
) -> Diagnostic {
    if while_thinking {
        return Diagnostic::error(
            "loader/a-setting-ignored-while-it-thinks",
            at,
            format!(
                "`{agent}` sets `{key}:`, and '{model}' takes no notice of it while it is \
                 thinking — which it does here, so the run would use the model's own {key} and \
                 nothing would say so."
            ),
            format!(
                "Write `thinking: none` under `settings:` to keep `{key}:` (the model then \
                 answers without reasoning first), or take `{key}:` out and let it think."
            ),
        );
    }
    let mut takes: Vec<&str> = rows
        .values()
        .filter(|r| r.kind == "language" && !r.ignores.iter().any(|k| k == key))
        .filter(|r| !r.ignores.is_empty() || !r.ignores_while_thinking.is_empty())
        .map(|r| r.name.as_str())
        .collect();
    takes.sort_unstable();
    takes.dedup();
    Diagnostic::error(
        "loader/a-setting-the-model-ignores",
        at,
        format!(
            "`{agent}` sets `{key}:`, and '{model}' takes no notice of `{key}` at all — the line \
             would change nothing about how it answers."
        ),
        if takes.is_empty() {
            format!("Take `{key}:` out, or pin a model that takes it.")
        } else {
            format!(
                "Take `{key}:` out, or pin a model the catalogue says takes it: {}.",
                takes.join(", ")
            )
        },
    )
}
