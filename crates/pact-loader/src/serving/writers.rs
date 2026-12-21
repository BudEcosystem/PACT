//! **One writer per field** (docs/101 §6 finding 4, §8.1 rule 5, §12 test 8;
//! docs/102 §8.7 rules 1 and 2): no field of a deployment is written while it
//! serves by two writers.
//!
//! Owner: slice S8 (phases 3-4).
//!
//! A pool whose count `follows:` a signal has a writer already — the
//! controller's count lane, which moves it inside its bounds. A `tuned`
//! decision has one too — the tuner lane, acting through the change its
//! `by:` names when it names one. A change that writes either again is a
//! second writer: the two would fight over one value, each undoing the
//! other, and nothing says which wins.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/two-writers-for-one-field` | a change `writes:` the count of a pool that `follows:` a signal (`replicas.pools.<pool>`, or anything under it written by a `scale` change); a change writes a path a `tuned` decision is kept by, and is not the change the decision's `by:` names; two changes write one path |
//!
//! The run-time half — a target's own controller left on beside the count
//! lane — is `serving/two-writers-at-run-time`, decided by
//! `pact_control::laws` over the observed state. A package's `shape` is held
//! to the same rule once merged, at the line the package wrote.
//!
//! # Why it is Rust
//!
//! The writers are spread over three groups (`replicas`, `changes`,
//! `decided`) and a package may supply any of them; whether two of them name
//! one field is a join across the merged deployment, which no attribute of
//! the schema can say.

use std::collections::BTreeMap;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::{Catalogue, Merged, span_of, text_of};

pub const TWO_WRITERS: &str = "serving/two-writers-for-one-field";

/// The verb that moves a count.
const SCALE: &str = "scale";

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let _ = cat;
    for m in merged {
        one(m, diags);
    }
}

struct Change<'a> {
    does: String,
    writes: String,
    node: &'a Node,
}

fn at_writes(c: &Change) -> Span {
    span_of(c.node, "writes").unwrap_or_else(|| c.node.span.clone())
}

fn one(m: &Merged, diags: &mut Diagnostics) {
    let d = &m.node;
    let changes: Vec<Change> = d
        .get("changes")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Change {
                does: c
                    .get("does")
                    .and_then(text_of)
                    .unwrap_or_else(|| "this change".to_string()),
                writes: c.get("writes").and_then(text_of)?,
                node: c,
            })
        })
        .collect();

    // The count lane: every pool whose count follows a signal.
    let follows: BTreeMap<String, (String, Span)> = d
        .get("replicas")
        .and_then(|r| r.get("pools"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter_map(|(pool, e)| {
            let signal = e.node.get("follows").and_then(text_of)?;
            let at = span_of(&e.node, "follows").unwrap_or_else(|| e.key_span.clone());
            Some((pool.clone(), (signal, at)))
        })
        .collect();
    for c in &changes {
        let segs: Vec<&str> = c.writes.split('.').collect();
        let ["replicas", "pools", pool, rest @ ..] = segs.as_slice() else {
            continue;
        };
        let writes_count = rest.is_empty() || rest == ["count"] || c.does == SCALE;
        let Some((signal, follows_at)) = follows.get(*pool) else {
            continue;
        };
        if !writes_count {
            continue;
        }
        diags.push(
            Diagnostic::error(
                TWO_WRITERS,
                at_writes(c),
                format!(
                    "The count of pool '{pool}' in '{name}' has two writers: it `follows: {signal}`, so the \
                     controller's count lane moves it, and the change '{does}' writes `{writes}` too. Two \
                     writers of one count undo each other, and nothing says which wins.",
                    name = m.name,
                    does = c.does,
                    writes = c.writes,
                ),
                format!(
                    "Keep one writer: take `writes: {writes}` off the change '{does}' (it then acts on the \
                     count the lane decides), or take `follows: {signal}` off the pool '{pool}', so the change \
                     is the one writer of its count.",
                    writes = c.writes,
                    does = c.does,
                ),
            )
            .with_related(follows_at.clone(), "the count lane writes this count"),
        );
    }

    // The tuner lane: every tuned decision, and the change it is kept by.
    let decided = d.get("decided").and_then(Node::as_map);
    for (path, entry) in decided.into_iter().flatten() {
        if entry.node.get("how").and_then(text_of).as_deref() != Some("tuned") {
            continue;
        }
        let by = entry.node.get("by").and_then(text_of);
        for c in changes.iter().filter(|c| c.writes == path.trim()) {
            if by.as_deref() == Some(c.does.as_str()) {
                continue;
            }
            let (whose, fix) = match &by {
                Some(by) => (
                    format!("the change '{by}' its `by:` names"),
                    format!(
                        "Let '{by}' be the one change that writes `{path}`: take `writes: {path}` off '{}'.",
                        c.does
                    ),
                ),
                None => (
                    "the tuner lane".to_string(),
                    format!(
                        "Take `writes: {path}` off '{does}', or name it in the decision — `by: {does}` — so the \
                         tuner lane acts through it.",
                        does = c.does
                    ),
                ),
            };
            diags.push(
                Diagnostic::error(
                    TWO_WRITERS,
                    at_writes(c),
                    format!(
                        "`{path}` in '{name}' has two writers: `decided:` says it is tuned while serving, by \
                         {whose}, and the change '{does}' writes it too.",
                        name = m.name,
                        does = c.does,
                    ),
                    fix,
                )
                .with_related(entry.key_span.clone(), "the decision that keeps it tuned"),
            );
        }
    }

    // Two changes, one path.
    let mut first: BTreeMap<&str, &Change> = BTreeMap::new();
    for c in &changes {
        match first.get(c.writes.as_str()) {
            Some(earlier) => diags.push(
                Diagnostic::error(
                    TWO_WRITERS,
                    at_writes(c),
                    format!(
                        "`{writes}` in '{name}' has two writers: the changes '{a}' and '{b}' both write it.",
                        writes = c.writes,
                        name = m.name,
                        a = earlier.does,
                        b = c.does,
                    ),
                    format!("Keep one of them as the writer of `{}`.", c.writes),
                )
                .with_related(at_writes(earlier), "the first writer"),
            ),
            None => {
                first.insert(c.writes.as_str(), c);
            }
        }
    }
}
