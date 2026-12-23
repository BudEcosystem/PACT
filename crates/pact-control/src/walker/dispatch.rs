//! **How one hop is dispatched** (docs/102 §6.6), read off the resolved
//! deployment's edge: the stage contract's envelope, or the moves a record's
//! `hand-off-protocol` entry is written in.
//!
//! The no-code line, held: nothing here names a connector, and nothing reads
//! a field of a hand-off. An entry is moves of a closed kernel — JSON pointers
//! set from one of four value sources, one copy, facts asked of the chosen
//! member, one failure policy — and this file turns those moves into
//! [`FieldSet`]s the walker sets without reading what they mean. The pointers
//! are opaque text to it; the guard test `the_walker_parses_no_hand_off_field`
//! holds that no pointer segment any record writes appears in this folder.
//!
//! **Order.** Every list of field sets is sorted by pointer, member facts by
//! fact name.
//!
//! **Values set in both requests.** `both-requests` is set in the producer's
//! request and in the consumer's, so its field sets are in both lists; a
//! value minted at one pointer is minted once per request and set wherever
//! that pointer is set (the two requests of a rendezvous meet on it).
//!
//! **The stage contract** is the rows of `spec/serving-fit.yaml`
//! `stage-contract:` (PACT's own envelope, named by PACT, not by an engine):
//! the request's rows are set, each from what its last segment names — the
//! revision the walker routes within, the hop being called, the token the
//! previous stage answered with — and `token_from` is the response row that
//! holds the next token.

use std::collections::BTreeMap;

use pact_loader::serving::resolved::ProtocolUse;
use serde_json::Value;

use super::{DispatchPlan, FieldSet, Member, PRODUCER_FAILURE, ValueSource};
use crate::agent::{CallShape, VerbCall};

/// What an `on-producer-failure` left out means (its `absent-means`).
pub const FAILURE_ABSENT: &str = "fail-consumer";

/// What a member fact's `per:` left out means.
pub const PER_ABSENT: &str = "member";

/// The value a source names, read from its one key. `None` for a source that
/// names none of the four (the checker refuses it where it is written).
pub fn source(v: &Value) -> Option<ValueSource> {
    let o = v.as_object()?;
    let text = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
    if let Some(literal) = o.get(super::VALUE_SOURCES[0]) {
        return Some(ValueSource::Literal(literal.clone()));
    }
    if let Some(m) = text(super::VALUE_SOURCES[1]) {
        return Some(ValueSource::Minted(m));
    }
    if let Some(m) = text(super::VALUE_SOURCES[2]) {
        return Some(ValueSource::Member(m));
    }
    text(super::VALUE_SOURCES[3]).map(ValueSource::FromResponse)
}

/// The field sets of a `{pointer: source}` map, sorted by pointer.
pub fn sets(map: Option<&Value>) -> Vec<FieldSet> {
    let mut out: Vec<FieldSet> = map
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(pointer, v)| {
            source(v).map(|source| FieldSet {
                pointer: pointer.clone(),
                source,
            })
        })
        .collect();
    out.sort_by(|a, b| a.pointer.cmp(&b.pointer));
    out
}

fn edit<'a>(entry: &'a Value, which: &str) -> Option<&'a Value> {
    entry.get(which).and_then(|e| e.get("set"))
}

fn joined(mut a: Vec<FieldSet>, b: Vec<FieldSet>) -> Vec<FieldSet> {
    a.extend(b);
    a.sort_by(|x, y| x.pointer.cmp(&y.pointer));
    a
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// A call shape as an entry writes it (`call-shape` of the schema).
pub fn call_shape(v: &Value) -> CallShape {
    let body = || sets(v.get("body"));
    match v.get("shape").and_then(Value::as_str).unwrap_or_default() {
        "http" => CallShape::Http {
            method: text(v, "method"),
            path: text(v, "path"),
            body: body(),
        },
        "http-then-poll" => CallShape::HttpThenPoll {
            method: text(v, "method"),
            path: text(v, "path"),
            body: body(),
            status_pointer: text(v, "status-pointer"),
            until_value: text(v, "until-value"),
        },
        "file-replace-then-reload" => CallShape::FileReplaceThenReload {
            file: text(v, "file"),
            reload_path: text(v, "reload-path"),
        },
        "signal" => CallShape::Signal(text(v, "signal")),
        "restart" => CallShape::Restart,
        _ => CallShape::Unsupported,
    }
}

/// What the walker does with the consumer's request when the producer's
/// fails, and the call that does it, if the entry writes one.
pub fn failure(entry: &Value) -> (String, Option<VerbCall>) {
    let Some(f) = entry.get("on-producer-failure") else {
        return (FAILURE_ABSENT.to_string(), None);
    };
    let then = f
        .get("then")
        .and_then(Value::as_str)
        .filter(|w| PRODUCER_FAILURE.contains(w))
        .unwrap_or(FAILURE_ABSENT)
        .to_string();
    let call = f.get("call").map(|c| VerbCall {
        verb: then.clone(),
        shape: call_shape(c),
        needs_first: Vec::new(),
        // A call made for one request: stopping it halfway leaves the request
        // failed, which is what it was made for.
        if_pre_empted: "abort-safe".to_string(),
        on_lease_expiry: "nothing".to_string(),
        reversible: false,
    });
    (then, call)
}

/// The dispatch plan of a protocol entry (not the stage contract).
pub fn protocol(p: &ProtocolUse) -> DispatchPlan {
    let entry = &p.entry;
    let both = sets(edit(entry, "both-requests"));
    let copy = entry.get("copy").map(|c| (text(c, "from-response"), text(c, "to-request")));
    let mut member_facts: Vec<(String, String, String, String)> = entry
        .get("member-facts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(fact, f)| {
            let per = f.get("per").and_then(Value::as_str).unwrap_or(PER_ABSENT);
            (fact.clone(), text(f, "probe"), text(f, "pointer"), per.to_string())
        })
        .collect();
    member_facts.sort();
    let (on_producer_failure, failure_call) = failure(entry);
    DispatchPlan::Protocol {
        connector: p.connector.clone(),
        member: Member::from_word(&p.dispatch).unwrap_or(Member::SequentialForward),
        producer: joined(sets(edit(entry, "producer-request")), both.clone()),
        consumer: joined(sets(edit(entry, "consumer-request")), both),
        copy,
        member_facts,
        on_producer_failure,
        failure_call,
    }
}

/// One row of `spec/serving-fit.yaml` `stage-contract:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeRow {
    pub pointer: String,
    /// `request` or `response`.
    pub r#in: String,
}

/// The stage contract's rows, as `pact` was built with them.
pub fn envelope() -> Vec<EnvelopeRow> {
    let Some(fit) = pact_loader::serving::lock::serving_fit() else {
        return Vec::new();
    };
    fit.get("stage-contract")
        .and_then(pact_doc::Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(EnvelopeRow {
                pointer: row.get("pointer")?.as_str()?.trim().to_string(),
                r#in: row.get("in")?.as_str()?.trim().to_string(),
            })
        })
        .collect()
}

fn last(pointer: &str) -> &str {
    pointer.rsplit('/').next().unwrap_or_default()
}

/// The stage contract's request for hop `hop` of a walk within `revision`.
pub fn stage_contract(revision: &str, hop: &str) -> DispatchPlan {
    let rows = envelope();
    let token_from = rows
        .iter()
        .find(|r| r.r#in == "response" && last(&r.pointer) == "token")
        .map(|r| r.pointer.clone())
        .unwrap_or_default();
    let values: BTreeMap<&str, ValueSource> = [
        ("revision", ValueSource::Literal(Value::String(revision.to_string()))),
        ("hop", ValueSource::Literal(Value::String(hop.to_string()))),
        ("token", ValueSource::FromResponse(token_from.clone())),
    ]
    .into_iter()
    .collect();
    let mut request: Vec<FieldSet> = rows
        .iter()
        .filter(|r| r.r#in == "request")
        .filter_map(|r| {
            values.get(last(&r.pointer)).map(|s| FieldSet {
                pointer: r.pointer.clone(),
                source: s.clone(),
            })
        })
        .collect();
    request.sort_by(|a, b| a.pointer.cmp(&b.pointer));
    DispatchPlan::StageContract { request, token_from }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Mutation, measured: dropping `both-requests` from the consumer's list
    /// fails the consumer assertion.
    #[test]
    fn an_entry_reads_as_moves_in_pointer_order() {
        let p = ProtocolUse {
            connector: "c".into(),
            dispatch: "concurrent-rendezvous".into(),
            entry: json!({
                "producer-request": {"set": {"/z": {"literal": 1}, "/a": {"minted": "uuid"}}},
                "both-requests": {"set": {"/m": {"minted": "u63"}}},
                "consumer-request": {"set": {"/b": {"member": "f"}}},
                "member-facts": {"f": {"probe": "/q", "pointer": "/x"}},
            }),
            stage_contract: false,
            plugin: None,
        };
        let DispatchPlan::Protocol { member, producer, consumer, member_facts, on_producer_failure, failure_call, .. } = protocol(&p) else {
            panic!("a protocol")
        };
        assert_eq!(member, Member::ConcurrentRendezvous);
        assert_eq!(producer.iter().map(|f| f.pointer.as_str()).collect::<Vec<_>>(), ["/a", "/m", "/z"]);
        assert_eq!(consumer.iter().map(|f| f.pointer.as_str()).collect::<Vec<_>>(), ["/b", "/m"]);
        assert_eq!(member_facts, vec![("f".into(), "/q".into(), "/x".into(), "member".into())]);
        assert_eq!(on_producer_failure, "fail-consumer");
        assert!(failure_call.is_none());
    }

    /// Mutation, measured: leaving the token out of the request fails the
    /// length assertion.
    #[test]
    fn the_stage_contract_is_the_envelope_of_the_fit_table() {
        let DispatchPlan::StageContract { request, token_from } = stage_contract("sha256:r", "h") else {
            panic!("the stage contract")
        };
        assert_eq!(token_from, "/pact/stage/token");
        assert_eq!(request.len(), 3, "{request:?}");
        assert!(request.contains(&FieldSet {
            pointer: "/pact/stage/hop".into(),
            source: ValueSource::Literal(json!("h"))
        }));
        assert!(request.contains(&FieldSet {
            pointer: "/pact/stage/token".into(),
            source: ValueSource::FromResponse("/pact/stage/token".into())
        }));
    }
}
