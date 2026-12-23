//! **A verb, realised** (docs/102 §6.4): the record of the pool's engine
//! maps each verb to one call of a closed set of shapes, or to none; and it
//! says what must hold first, what pre-empting the call leaves and what the
//! unit does when the control plane's lease on it runs out. This module reads
//! that into a [`VerbCall`] and says what follows when a call is pre-empted
//! ([`after_pre_emption`]) or its lease expires ([`on_lease_expiry`]).
//!
//! Owner: slice S3.
//!
//! The verb's token is looked up under the pool's capability key as the
//! resolved deployment holds it (engine and build, platform, device class,
//! connector, layout), so a verb a plugin installed into this build adds is
//! found as the checker found it. A verb with no `call:` realises as
//! [`CallShape::Unsupported`]: the caller (the planner) makes the change a
//! unit replacement (class U) instead. A body is read as JSON pointers, each
//! with its value source, sorted by pointer.
//!
//! | `if-pre-empted` | [`Outcome`] |
//! |---|---|
//! | `abort-safe` | [`Outcome::Aborted`]: nothing changed; the unit stays routable at its revision |
//! | `completes` | [`Outcome::Completes`]: the change finishes on its own; the next op waits for it |
//! | `poison-unit` (and any word the kernel does not have) | [`Outcome::Unroutable`]: the unit is marked unroutable and replaced at its own revision, by the fault lane |

use pact_loader::serving::capability::{self, Key};
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::verbs::unsaid;
use pact_loader::serving::{Catalogue, text_of, words};

use pact_doc::Node;

use super::{CallShape, VerbCall};
use crate::Refusal;
use crate::walker::{FieldSet, ValueSource};

/// The rule a verb the pool's engine does not list is refused under.
pub const CANNOT: &str = "serving/an-engine-that-cannot";
/// The rule a verb whose record leaves out what holds around it is refused
/// under.
pub const UNSAID: &str = "serving/a-verb-with-unsaid-semantics";

/// The capability key of a resolved pool, in the shape lookups take.
pub fn key_of(rd: &ResolvedDeployment, pool: &str) -> Option<Key> {
    let k = &rd.pool(pool)?.engine.key;
    Some(Key {
        engine: k.engine.clone(),
        platform: k.platform.as_ref().and_then(|p| p.version.clone().map(|v| (p.name.clone(), v))),
        device_class: k.device_class.clone(),
        connector: k.connector.clone(),
        layout: k.layout.clone(),
    })
}

/// The call that makes `verb` on `pool` of `rd` (see the module notes).
/// `Err` when the pool's engine does not list the verb, or its record leaves
/// out what holds around it.
// The plan's signature (§3.5): a refusal is the render crate's data, not
// boxed, so every slice handles it the same way.
#[allow(clippy::result_large_err)]
pub fn realise(rd: &ResolvedDeployment, pool: &str, verb: &str, cat: &Catalogue) -> Result<VerbCall, Refusal> {
    let Some(key) = key_of(rd, pool) else {
        return Err(Refusal::new(
            CANNOT,
            format!("Deployment '{}' has no pool '{pool}' to make '{verb}' on", rd.deployment),
            format!("pool '{pool}'"),
            "it has no such pool",
            "Name a pool of the deployment",
        ));
    };
    let Some(found) = capability::found_under(cat, &key, "verbs", verb) else {
        let listed = capability::available(cat, &key, "verbs");
        return Err(Refusal::new(
            CANNOT,
            format!("Pool '{pool}' runs engine '{}', whose record does not list the verb '{verb}'", key.engine),
            format!("'{verb}' under `verbs`"),
            format!("it lists {}", if listed.is_empty() { "none".to_string() } else { listed.join(", ") }),
            "Name a verb the engine lists, or make the change by replacing the unit",
        )
        .on(format!("pools.{pool}.engine")));
    };
    verb_call(verb, found.token.node).map_err(|r| r.on(format!("pools.{pool}.engine")))
}

/// A verb token read as a [`VerbCall`]. `Err` when it leaves out what holds
/// around it, or a field its call's shape needs.
#[allow(clippy::result_large_err)]
pub fn verb_call(verb: &str, token: &Node) -> Result<VerbCall, Refusal> {
    let missing = unsaid(token);
    if !missing.is_empty() {
        return Err(Refusal::new(
            UNSAID,
            format!("The record of the verb '{verb}' does not say {}", missing.join(", ")),
            "what must hold first, what pre-empting it leaves, what the unit does when its lease runs out, and how the call is made",
            format!("it leaves out {}", missing.join(", ")),
            "Write them on the verb in the engine's record, each read from the engine's own documentation",
        ));
    }
    let mut needs_first = words(token.get("needs-first"));
    needs_first.sort();
    needs_first.dedup();
    let word = |f: &str| token.get(f).and_then(text_of).unwrap_or_default();
    Ok(VerbCall {
        verb: verb.to_string(),
        shape: shape_of(token.get("call")),
        needs_first,
        if_pre_empted: word("if-pre-empted"),
        on_lease_expiry: word("on-lease-expiry"),
        reversible: word("reversible") == "yes",
    })
}

/// A `call:` read as one of the call-shape kernel's shapes; none (or a
/// shape the kernel does not have) is [`CallShape::Unsupported`].
pub fn shape_of(call: Option<&Node>) -> CallShape {
    let Some(call) = call else {
        return CallShape::Unsupported;
    };
    let field = |f: &str| call.get(f).and_then(text_of).unwrap_or_default();
    match field("shape").as_str() {
        "http" => CallShape::Http {
            method: field("method"),
            path: field("path"),
            body: body_of(call.get("body")),
        },
        "http-then-poll" => CallShape::HttpThenPoll {
            method: field("method"),
            path: field("path"),
            body: body_of(call.get("body")),
            status_pointer: field("status-pointer"),
            until_value: field("until-value"),
        },
        "file-replace-then-reload" => CallShape::FileReplaceThenReload {
            file: field("file"),
            reload_path: field("reload-path"),
        },
        "signal" => CallShape::Signal(field("signal")),
        "restart" => CallShape::Restart,
        _ => CallShape::Unsupported,
    }
}

/// A body: each JSON pointer with its value source, sorted by pointer. An
/// entry that names no source of the kernel is left out (the schema has
/// refused it where it is written).
fn body_of(body: Option<&Node>) -> Vec<FieldSet> {
    let mut out: Vec<FieldSet> = body
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter_map(|(pointer, e)| {
            let n = &e.node;
            let source = if let Some(v) = n.get("literal") {
                ValueSource::Literal(v.to_json())
            } else if let Some(m) = n.get("minted").and_then(text_of) {
                ValueSource::Minted(m)
            } else if let Some(m) = n.get("member").and_then(text_of) {
                ValueSource::Member(m)
            } else {
                ValueSource::FromResponse(n.get("from-response").and_then(text_of)?)
            };
            Some(FieldSet { pointer: pointer.clone(), source })
        })
        .collect();
    out.sort_by(|a, b| a.pointer.cmp(&b.pointer));
    out
}

/// What a pre-empted call leaves (see the module notes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed: the unit stays routable at its revision, and the op
    /// may be tried again.
    Aborted,
    /// The change finishes on its own: the next op waits for it.
    Completes,
    /// The unit's state is unknown: it is marked unroutable and replaced at
    /// its own revision (the fault lane), never at the target's.
    Unroutable,
}

impl Outcome {
    pub const WORDS: &'static [&'static str] = &["aborted", "completes", "unroutable"];

    pub fn word(self) -> &'static str {
        match self {
            Outcome::Aborted => "aborted",
            Outcome::Completes => "completes",
            Outcome::Unroutable => "unroutable",
        }
    }

    /// Whether the unit may take traffic once the call is pre-empted.
    pub fn routable(self) -> bool {
        self != Outcome::Unroutable
    }

    /// Whether the unit is replaced, at its own revision.
    pub fn replaced_at_own_revision(self) -> bool {
        self == Outcome::Unroutable
    }
}

/// What follows when `call` is pre-empted halfway: from its
/// `if-pre-empted`, failing closed on a word the kernel does not have.
pub fn after_pre_emption(call: &VerbCall) -> Outcome {
    match call.if_pre_empted.as_str() {
        "abort-safe" => Outcome::Aborted,
        "completes" => Outcome::Completes,
        _ => Outcome::Unroutable,
    }
}

/// What a unit does when the control plane's lease on it runs out in the
/// middle of `call`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseOutcome {
    /// It takes traffic again as it was (a drained unit is undrained).
    Resume,
    /// It stays as it is, taking no new change, until a holder of a new lease
    /// decides.
    Hold,
    /// Nothing: the verb leaves no state a lease guards.
    Nothing,
}

impl LeaseOutcome {
    pub const WORDS: &'static [&'static str] = &["resume", "hold", "nothing"];

    pub fn word(self) -> &'static str {
        match self {
            LeaseOutcome::Resume => "resume",
            LeaseOutcome::Hold => "hold",
            LeaseOutcome::Nothing => "nothing",
        }
    }
}

/// What the unit does when its lease expires in the middle of `call`: from
/// its `on-lease-expiry`, holding on a word the kernel does not have.
pub fn on_lease_expiry(call: &VerbCall) -> LeaseOutcome {
    match call.on_lease_expiry.as_str() {
        "resume" => LeaseOutcome::Resume,
        "nothing" => LeaseOutcome::Nothing,
        _ => LeaseOutcome::Hold,
    }
}
