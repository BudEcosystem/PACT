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

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};
use pact_schema::Ty;
use pact_schema::coerce::{self, Coerced};

const MOST: &str = "runs-at-once-at-most";
const READY: &str = "kept-ready-for";
const GROWS: &str = "grows-with-demand";
const STREAMS: &str = "streams-the-answer";

fn whole(serving: &Map, line: &str) -> Option<i64> {
    match coerce::check(&serving.get(line)?.node, &Ty::Integer)? {
        Coerced::Integer(n) => Some(n),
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

pub fn check(document: &Node, diags: &mut Diagnostics) {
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
