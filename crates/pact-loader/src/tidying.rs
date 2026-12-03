//! **What a tidying step folds into** (P24).
//!
//! `folds-into:` says what the summaries of a `summarise-older` step become —
//! one summary rewritten each time, or one more per tidy. It is a line on every
//! step because a step is one group, and only one of the five moves writes a
//! summary: on `shorten-long-results`, `drop-parts`, `quote-older` or
//! `keep-recent-only` nothing is folded, so the line is read by nothing. The
//! schema cannot say so — `needed-when:` runs from a value to the line it
//! needs, never from a line to the value it needs beside it.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-fold-on-a-step-that-folds-nothing` | a tidying step writes `folds-into:` and its `what:` is not `summarise-older` |

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

const FOLDS: &str = "summarise-older";

pub fn check(document: &Node, diags: &mut Diagnostics) {
    for (policy, entry) in document
        .get("context-policies")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        for step in entry
            .node
            .get("then")
            .map(crate::workflows::list)
            .unwrap_or_default()
        {
            let Some(folds) = step.as_map().and_then(|m| m.get("folds-into")) else {
                continue;
            };
            let Some(what) = step.get("what").and_then(Node::as_str).map(str::trim) else {
                continue;
            };
            if what == FOLDS {
                continue;
            }
            diags.push(Diagnostic::error(
                "loader/a-fold-on-a-step-that-folds-nothing",
                folds.key_span.clone().merge(&folds.node.span),
                format!(
                    "A step of '{policy}' says what its summaries fold into, and it does \
                     `{what}`, which writes no summary — so `folds-into:` is read by nothing."
                ),
                format!("Take `folds-into:` out, or make the step `what: {FOLDS}`."),
            ));
        }
    }
}
