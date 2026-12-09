//! **Rules and patterns the runtime keeps itself** (P24).
//!
//! `provided-by: the-runtime` on a policy says the system that runs this tree
//! keeps the policy's rules, under `alias:` — one it ships, or one written in
//! its own editor in words PACT has none for. The file then says only whom it
//! covers. On a detector it says the runtime recognises the thing itself, and
//! sentences may name it as they name a card number. Either way PACT checks
//! nothing inside what the runtime keeps.
//!
//! Each line here means something under one of the two choices and nothing
//! under the other, and the schema holds a line to its type, never to the
//! choice beside it — so a rule written in a policy the runtime keeps, or a
//! pattern on a detector it recognises itself, would load and be read by
//! nothing. Held here:
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/rules-the-runtime-keeps` | a policy says `provided-by: the-runtime` and writes `ask-a-person:`, `refuse:` or `tell-a-person:` |
//! | `loader/a-line-only-the-runtime-reads` | `asks:` on a policy whose rules are in the file |
//! | `loader/patterns-the-runtime-keeps` | a detector says `provided-by: the-runtime` and writes `looks-like:` |
//! | `loader/a-detector-that-recognises-nothing` | a detector writes no `looks-like:` and does not say `provided-by: the-runtime` |

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::{Map, Node};

const THE_RUNTIME: &str = "the-runtime";

/// Whether a policy or a detector says the runtime keeps what it stands for.
pub fn kept_by_the_runtime(node: &Node) -> bool {
    node.get("provided-by")
        .and_then(Node::as_str)
        .is_some_and(|p| p.trim() == THE_RUNTIME)
}

fn entries<'d>(document: &'d Node, kind: &str) -> impl Iterator<Item = (&'d String, &'d pact_doc::Entry)> {
    document.get(kind).and_then(Node::as_map).into_iter().flatten()
}

/// A line inside `node` is already told as a misspelt setting, so the one it
/// was meant to be is missing for that reason.
fn misspelt_inside(node: &Node, diags: &Diagnostics) -> bool {
    diags.items().iter().any(|d| {
        d.rule == "schema/unknown-field"
            && d.span.file == node.span.file
            && d.span.byte_start >= node.span.byte_start
            && d.span.byte_end <= node.span.byte_end
    })
}

/// Every check above, over the loaded document.
pub fn check(document: &Node, diags: &mut Diagnostics) {
    for (name, entry) in entries(document, "policies") {
        let Some(map) = entry.node.as_map() else {
            continue;
        };
        policy(name, &entry.node, map, diags);
    }
    for (name, entry) in entries(document, "detectors") {
        let Some(map) = entry.node.as_map() else {
            continue;
        };
        detector(name, &entry.node, map, diags);
    }
}

fn policy(name: &str, node: &Node, map: &Map, diags: &mut Diagnostics) {
    if kept_by_the_runtime(node) {
        for list in crate::approvals::CALL_RULES {
            let Some(written) = map.get(list) else {
                continue;
            };
            diags.push(Diagnostic::error(
                "loader/rules-the-runtime-keeps",
                written.key_span.clone(),
                format!(
                    "'{name}' says the system that runs this keeps its rules, and writes \
                     `{list}:` as well — the runtime keeps its own rules under its own name, so \
                     these would govern nothing."
                ),
                "Move these rules to a policy of their own, or take `provided-by: the-runtime` \
                 off."
                    .to_string(),
            ));
        }
    } else if let Some(asks) = map.get("asks") {
        diags.push(Diagnostic::error(
            "loader/a-line-only-the-runtime-reads",
            asks.key_span.clone(),
            format!(
                "'{name}' writes `asks:`, which only a policy the runtime keeps reads — the rules \
                 in this file each name their own `question:`, so this line is read by nothing."
            ),
            "Delete `asks:` and name the question on each rule — or, if the system that runs \
             this keeps these rules, write `provided-by: the-runtime` with its `alias:`."
                .to_string(),
        ));
    }
}

fn detector(name: &str, node: &Node, map: &Map, diags: &mut Diagnostics) {
    if node.get(pact_doc::UNLOADED).is_some() {
        return;
    }
    let patterns = map.get("looks-like");
    if kept_by_the_runtime(node) {
        if let Some(written) = patterns {
            diags.push(Diagnostic::error(
                "loader/patterns-the-runtime-keeps",
                written.key_span.clone(),
                format!(
                    "'{name}' says the system that runs this recognises it itself, and writes \
                     `looks-like:` as well — two things would say what it looks like, and \
                     nothing says which one a run goes by."
                ),
                "Delete `looks-like:` and let the runtime recognise it, or take `provided-by: \
                 the-runtime` off and keep the patterns."
                    .to_string(),
            ));
        }
    } else if patterns.is_none() && !misspelt_inside(node, diags) {
        diags.push(Diagnostic::error(
            "loader/a-detector-that-recognises-nothing",
            node.span.start_of_block(),
            format!(
                "'{name}' says what it is and nothing about what it looks like, so a sentence \
                 naming it would recognise nothing."
            ),
            "Add the patterns it matches under `looks-like:` — a line like `- ORD-[0-9]{8}` — \
             or, if the system that runs this recognises it itself, `provided-by: the-runtime` \
             with its `alias:`."
                .to_string(),
        ));
    }
}
