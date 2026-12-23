//! **protocols** — the stage contract and the hand-off protocol maps (docs/102
//! §6.6): a `hand-off-protocol` entry is a hand-off written as data, from a
//! closed set of moves the route walker makes — JSON pointers set from one of
//! four value sources, one copy from the first answer into the second
//! request, facts asked of the chosen member, and what to do when the first
//! request fails. An entry that does not read as those moves is refused
//! here, on the record that writes it, before any deployment uses it.
//!
//! Owner: slice S2 (phases 3-4). Wired into [`super::check`] after
//! `launch::check`.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-protocol-entry-that-does-not-read` | in an engine record's or an engine plugin's `hand-off-protocol` entry: a pointer (a key under `set:`, `copy.from-response`, `copy.to-request`, a member fact's `pointer`, a `from-response` source, a key of a call's `body`, a call's `status-pointer`) that is not an RFC 6901 JSON pointer; a `member:` source naming no key of the entry's `member-facts`; a value source that names no source at all (`{}`); `copy` on an entry whose `dispatch` is not `sequential-forward` (there is no first answer to copy from until the first request is answered); `consumer-only` with something set in the producer's request (`producer-request` or `both-requests`: no producer request is sent); one pointer set both in `both-requests` and in one of the two requests (two values for one place); `on-producer-failure: {then: abort-consumer}` with no `call` (the abort is a call to the consumer's engine, and nothing says which) |
//!
//! An `on-producer-failure` left out is `fail-consumer`, its `absent-means`:
//! the walker holds both requests and can always fail the consumer's. It is
//! not refused.
//!
//! The existing `serving/engine-state-with-no-protocol` (in
//! [`super::topology`]) keeps refusing a hand-off of engine state that no
//! entry and no stage contract can carry; this file says nothing of a
//! deployment.
//!
//! A record whose `record-basis` is `baseline` decides nothing: what it would
//! refuse arrives as a note ([`super::decide_on`]).

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};

use super::{Basis, Catalogue, Merged, decide_on, text_of};

/// The rule every refusal of this file is under.
pub const DOES_NOT_READ: &str = "serving/a-protocol-entry-that-does-not-read";

/// The value sources of the dispatch kernel (`spec/kernel.yaml`
/// `kernels.value-sources`), the field names of the schema's `value-source`.
const SOURCES: [&str; 4] = ["literal", "minted", "member", "from-response"];

/// Whether `text` is a JSON pointer (RFC 6901 §3): empty, or `/`-separated
/// reference tokens in which every `~` is followed by `0` or `1`.
pub fn is_pointer(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    let bytes = rest.as_bytes();
    bytes
        .iter()
        .enumerate()
        .all(|(i, b)| *b != b'~' || matches!(bytes.get(i + 1), Some(b'0' | b'1')))
}

/// Every rule of this file, over every engine record and engine plugin of the
/// catalogue. The deployments are not read: an entry is refused where it is
/// written, whether a deployment uses it or not.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let _ = merged;
    let mut out = Vec::new();
    for (name, entry) in cat.engines().into_iter().flatten() {
        let record = &entry.node;
        if let Some(section) = record.get("hand-off-protocol").and_then(Node::as_map) {
            entries(&format!("engines/{name}"), Basis::of_record(record), section, &mut out);
        }
    }
    for (name, entry) in cat.subject("engine-plugins").into_iter().flatten() {
        let record = &entry.node;
        if let Some(section) = record.get("tokens").and_then(|t| t.get("hand-off-protocol")).and_then(Node::as_map) {
            entries(&format!("records/engine-plugins/{name}"), Basis::of_record(record), section, &mut out);
        }
    }
    for d in out {
        diags.push(d);
    }
}

fn entries(record: &str, basis: Basis, section: &Map, out: &mut Vec<Diagnostic>) {
    for (key, e) in section {
        let mut said = Vec::new();
        one(record, key, &e.node, &mut said);
        out.extend(said.into_iter().map(|d| decide_on(basis, d)));
    }
}

fn refuse(span: Span, record: &str, key: &str, what: String, fix: String) -> Diagnostic {
    Diagnostic::error(
        DOES_NOT_READ,
        span,
        format!("The `hand-off-protocol` entry '{key}' of {record} does not read as a hand-off the route walker can make: {what}"),
        fix,
    )
}

/// The `set:` map of one of an entry's request edits.
fn set_of<'a>(entry: &'a Node, edit: &str) -> Option<&'a Map> {
    entry.get(edit).and_then(|e| e.get("set")).and_then(Node::as_map)
}

fn one(record: &str, key: &str, entry: &Node, out: &mut Vec<Diagnostic>) {
    let dispatch = entry.get("dispatch").and_then(text_of).unwrap_or_default();
    let facts: Vec<String> = entry
        .get("member-facts")
        .and_then(Node::as_map)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();

    // Pointers and sources of the three request edits.
    for edit in ["producer-request", "consumer-request", "both-requests"] {
        for (pointer, e) in set_of(entry, edit).into_iter().flatten() {
            pointer_reads(record, key, pointer, &e.key_span, &format!("`{edit}.set`"), out);
            source_reads(record, key, &e.node, &facts, &format!("`{edit}.set.{pointer}`"), out);
        }
    }
    // One place, two values.
    if let Some(both) = set_of(entry, "both-requests") {
        for edit in ["producer-request", "consumer-request"] {
            for (pointer, e) in set_of(entry, edit).into_iter().flatten() {
                if both.contains_key(pointer) {
                    out.push(refuse(
                        e.key_span.clone(),
                        record,
                        key,
                        format!("'{pointer}' is set in both `both-requests` and `{edit}`, so its request would be given two values for one place."),
                        format!("Set '{pointer}' in one of them: `both-requests` for a value both requests carry, `{edit}` for one only this request does."),
                    ));
                }
            }
        }
    }
    // The copy.
    if let Some(copy) = entry.get("copy") {
        for field in ["from-response", "to-request"] {
            if let Some(p) = copy.get(field) {
                pointer_reads(record, key, &text_of(p).unwrap_or_default(), &p.span, &format!("`copy.{field}`"), out);
            }
        }
        if !dispatch.is_empty() && dispatch != "sequential-forward" {
            out.push(refuse(
                copy.span.clone(),
                record,
                key,
                format!(
                    "it copies from the first pool's answer into the second pool's request, and its `dispatch` is '{dispatch}', which sends the second request before the first is answered."
                ),
                "Write `dispatch: sequential-forward` (the second request waits for the first answer), or set the second request's values from `member-facts` or a `minted` value both requests share.".to_string(),
            ));
        }
    }
    // Producer edits on an entry that sends no producer request.
    if dispatch == "consumer-only" {
        for edit in ["producer-request", "both-requests"] {
            if let Some(e) = entry.get(edit) {
                out.push(refuse(
                    e.span.clone(),
                    record,
                    key,
                    format!("its `dispatch` is `consumer-only`, so no request is sent to the producer, and `{edit}` sets something in it."),
                    format!("Take `{edit}` out, or write the dispatch that does send the producer a request."),
                ));
            }
        }
    }
    // Member facts.
    for (fact, e) in entry.get("member-facts").and_then(Node::as_map).into_iter().flatten() {
        if let Some(p) = e.node.get("pointer") {
            pointer_reads(record, key, &text_of(p).unwrap_or_default(), &p.span, &format!("`member-facts.{fact}.pointer`"), out);
        }
    }
    // What happens when the producer fails.
    if let Some(failure) = entry.get("on-producer-failure") {
        let then = failure.get("then").and_then(text_of).unwrap_or_default();
        let call = failure.get("call");
        if then == "abort-consumer" && call.is_none() {
            out.push(refuse(
                failure.span.clone(),
                record,
                key,
                "on a failed producer it aborts the consumer's request, and names no `call` to abort it with.".to_string(),
                "Write the call the consumer's engine takes to abort a request — `call: {shape: http, method: POST, path: <its abort path>}` — with its source, or `then: fail-consumer`.".to_string(),
            ));
        }
        if let Some(call) = call {
            for (pointer, e) in call.get("body").and_then(Node::as_map).into_iter().flatten() {
                pointer_reads(record, key, pointer, &e.key_span, "`on-producer-failure.call.body`", out);
                source_reads(record, key, &e.node, &facts, &format!("`on-producer-failure.call.body.{pointer}`"), out);
            }
            if let Some(p) = call.get("status-pointer") {
                pointer_reads(record, key, &text_of(p).unwrap_or_default(), &p.span, "`on-producer-failure.call.status-pointer`", out);
            }
        }
    }
}

fn pointer_reads(record: &str, key: &str, pointer: &str, span: &Span, place: &str, out: &mut Vec<Diagnostic>) {
    if is_pointer(pointer) {
        return;
    }
    out.push(refuse(
        span.clone(),
        record,
        key,
        format!("'{pointer}' in {place} is not a JSON pointer (RFC 6901): a pointer is empty or starts with `/`, and writes `~` only as `~0` or `~1`."),
        format!("Write the place as a JSON pointer — `/{}` — escaping `~` as `~0` and `/` inside a name as `~1`.", pointer.trim_start_matches('/')),
    ));
}

fn source_reads(record: &str, key: &str, source: &Node, facts: &[String], place: &str, out: &mut Vec<Diagnostic>) {
    let Some(map) = source.as_map() else {
        return;
    };
    if !SOURCES.iter().any(|s| map.contains_key(*s)) {
        // An unknown field is the schema's to refuse; an empty one is ours.
        if map.is_empty() {
            out.push(refuse(
                source.span.clone(),
                record,
                key,
                format!("{place} says no source for its value."),
                "Write one of `literal:`, `minted:`, `member:` or `from-response:`.".to_string(),
            ));
        }
        return;
    }
    if let Some(m) = map.get("member") {
        let fact = text_of(&m.node).unwrap_or_default();
        if !facts.contains(&fact) {
            let have = if facts.is_empty() {
                "the entry has no `member-facts`".to_string()
            } else {
                format!("its `member-facts` are {}", facts.iter().map(|f| format!("'{f}'")).collect::<Vec<_>>().join(", "))
            };
            out.push(refuse(
                m.node.span.clone(),
                record,
                key,
                format!("{place} is the member fact '{fact}', and {have}."),
                format!("Add `member-facts: {{{fact}: {{probe: <path>, pointer: <pointer>}}}}` with where the member answers it, or name a fact the entry has."),
            ));
        }
    }
    if let Some(p) = map.get("from-response") {
        pointer_reads(record, key, &text_of(&p.node).unwrap_or_default(), &p.node.span, &format!("{place}'s `from-response`"), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reading `a_protocol_entry_that_does_not_read_is_refused` holds
    /// end to end (its pointer test fails when this check is skipped).
    #[test]
    fn a_pointer_is_read_as_rfc_6901_reads_it() {
        assert!(is_pointer("/kv/x_y"));
        assert!(!is_pointer("kv"));
        assert!(is_pointer(""));
        assert!(is_pointer("/a~1b/c~0d"));
        assert!(!is_pointer("/a~2"));
        assert!(!is_pointer("/a~"));
    }
}
