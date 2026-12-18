//! **How an agent is served to everybody at once** (P24).
//!
//! `serving:` is what a runtime that serves an agent to many callers keeps per
//! agent: how many of its runs may go at once, how many it keeps ready, whether
//! it may grow, how fast runs may start, and whether the answer is handed over
//! as it is written. Each line is a figure of its own and the schema holds each;
//! what it cannot hold is two of them against each other, or one against the
//! agent's own `answers-with:` and `checked-by:`.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/ready-for-more-than-it-may-run` | `kept-ready-for:` is more than `runs-at-once-at-most:` |
//! | `loader/room-to-grow-that-is-not-there` *(warning)* | `grows-with-demand: yes` with no `runs-at-once-at-most:` to grow to, or with `kept-ready-for:` already at it |
//! | `loader/a-streamed-answer-read-before-it-is-checked` *(warning)* | `streams-the-answer: yes` on an agent that `answers-with:` a shape or is `checked-by:` rules |
//! | `loader/usually-more-at-once-than-it-may-run` *(warning)* | `typical-at-once:` is more than `runs-at-once-at-most:` (P25) |
//! | `loader/a-typical-answer-longer-than-it-may-be` *(warning)* | `typical-output:` is more than `settings.max-tokens:` (P25) |
//! | `loader/a-typical-call-bigger-than-the-model-holds` *(warning)* | `typical-input:` is more than the `context-window` of the model the agent runs on (P25) |

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};
use pact_schema::Ty;
use pact_schema::coerce::{self, Coerced};

const MOST: &str = "runs-at-once-at-most";
const READY: &str = "kept-ready-for";
const GROWS: &str = "grows-with-demand";
const STREAMS: &str = "streams-the-answer";
const TYPICAL_AT_ONCE: &str = "typical-at-once";
const TYPICAL_IN: &str = "typical-input";
const TYPICAL_OUT: &str = "typical-output";

fn whole(serving: &Map, line: &str) -> Option<i64> {
    match coerce::check(&serving.get(line)?.node, &Ty::Integer)? {
        Coerced::Integer(n) => Some(n),
        _ => None,
    }
}

fn tokens(serving: &Map, line: &str) -> Option<u64> {
    match coerce::check(&serving.get(line)?.node, &Ty::Size)? {
        Coerced::Size(n) => Some(n),
        _ => None,
    }
}

fn yes(serving: &Map, line: &str) -> bool {
    serving.get(line).is_some_and(|e| {
        matches!(
            coerce::check(&e.node, &Ty::YesNo),
            Some(Coerced::YesNo(true))
        )
    })
}

fn at(serving: &Map, line: &str) -> Option<Span> {
    serving
        .get(line)
        .map(|e| e.key_span.clone().merge(&e.node.span))
}

pub fn check(document: &Node, builtin: &str, diags: &mut Diagnostics) {
    let rows = crate::modelkinds::catalogue(builtin, document);
    let default = document
        .get("models")
        .and_then(|m| m.get("default"))
        .and_then(Node::as_str)
        .map(str::to_string);
    for (agent, entry) in document
        .get("agents")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let Some(serving) = entry.node.get("serving").and_then(Node::as_map) else {
            continue;
        };
        let most = whole(serving, MOST);
        let ready = whole(serving, READY);
        if let (Some(most), Some(ready), Some(span)) = (most, ready, at(serving, READY))
            && ready > most
        {
            diags.push(Diagnostic::error(
                "loader/ready-for-more-than-it-may-run",
                span,
                format!(
                    "`{agent}` is kept ready for {ready} runs at once, and may run {most} at once \
                     at most — so what it is kept ready for can never be used."
                ),
                format!("Make `{READY}:` {most} or less, or raise `{MOST}:`."),
            ));
        }
        if yes(serving, GROWS)
            && let Some(span) = at(serving, GROWS)
        {
            match (most, ready) {
                (None, _) => diags.push(Diagnostic::warning(
                    "loader/room-to-grow-that-is-not-there",
                    span,
                    format!(
                        "`{agent}` may grow as more runs arrive, and nothing says how far: it \
                         grows up to `{MOST}:`, which is not written."
                    ),
                    format!("Write `{MOST}:`, or take `{GROWS}:` out and let the runtime decide."),
                )),
                (Some(most), Some(ready)) if ready == most => diags.push(Diagnostic::warning(
                    "loader/room-to-grow-that-is-not-there",
                    span,
                    format!(
                        "`{agent}` may grow as more runs arrive, and it is already kept ready for \
                         {most}, which is as many as it may run at once — so it never has room \
                         to grow."
                    ),
                    format!("Make `{READY}:` smaller than {most}, or take `{GROWS}:` out."),
                )),
                _ => {}
            }
        }
        if let (Some(most), Some(typical), Some(span)) = (
            most,
            whole(serving, TYPICAL_AT_ONCE),
            at(serving, TYPICAL_AT_ONCE),
        ) && typical > most
        {
            diags.push(Diagnostic::warning(
                "loader/usually-more-at-once-than-it-may-run",
                span,
                format!(
                    "`{agent}` usually has {typical} calls going at once, and may run {most} at \
                     once at most — so a typical moment already has calls waiting their turn."
                ),
                format!("Make `{TYPICAL_AT_ONCE}:` {most} or less, or raise `{MOST}:`."),
            ));
        }
        let answer = entry
            .node
            .get("settings")
            .and_then(|s| s.get("max-tokens"))
            .and_then(|n| match coerce::check(n, &Ty::Integer) {
                Some(Coerced::Integer(n)) => u64::try_from(n).ok(),
                _ => None,
            });
        if let (Some(answer), Some(typical), Some(span)) = (
            answer,
            tokens(serving, TYPICAL_OUT),
            at(serving, TYPICAL_OUT),
        ) && typical > answer
        {
            diags.push(Diagnostic::warning(
                "loader/a-typical-answer-longer-than-it-may-be",
                span,
                format!(
                    "`{agent}` usually gets {typical} back from a call, and `max-tokens:` stops \
                     every answer at {answer} — so a typical answer is cut short."
                ),
                format!("Make `{TYPICAL_OUT}:` {answer} or less, or raise `max-tokens:`."),
            ));
        }
        let runs_on = entry
            .node
            .get("model")
            .map(crate::pins::id_words)
            .and_then(|ids| ids.first().map(|id| id.trim().to_string()))
            .or_else(|| default.clone());
        if let (Some(model), Some(typical), Some(span)) = (
            runs_on,
            tokens(serving, TYPICAL_IN),
            at(serving, TYPICAL_IN),
        ) && let Some(window) = rows.get(&model).and_then(|row| row.context_window)
            && typical > window
        {
            diags.push(Diagnostic::warning(
                "loader/a-typical-call-bigger-than-the-model-holds",
                span,
                format!(
                    "`{agent}` usually sends {typical} in a call, and `{model}` holds {window} \
                     at once — so a typical call does not fit the model it runs on."
                ),
                format!("Make `{TYPICAL_IN}:` {window} or less, or pin a model that holds more."),
            ));
        }
        if yes(serving, STREAMS)
            && let Some(span) = at(serving, STREAMS)
        {
            let held: Vec<&str> = ["answers-with", "checked-by"]
                .into_iter()
                .filter(|line| entry.node.get(line).is_some())
                .collect();
            if !held.is_empty() {
                diags.push(Diagnostic::warning(
                    "loader/a-streamed-answer-read-before-it-is-checked",
                    span,
                    format!(
                        "`{agent}` hands its answer over as it is written, and the answer is held \
                         to `{}:` — so whoever reads it as it comes reads words that may still be \
                         refused and asked for again.",
                        held.join(":` and `")
                    ),
                    "Take `streams-the-answer:` out, or tell whoever reads the stream that \
                     nothing in it is final until the run ends.",
                ));
            }
        }
    }
}
