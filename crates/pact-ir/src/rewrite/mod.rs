//! **Rewrites as data** (docs/102 §7.5 first half; plan §4.3).
//!
//! Owner: slice S3. The foundation wrote the types and signatures below; S3
//! fills the bodies in the submodules and may ADD public items here, but
//! never changes or removes one the foundation wrote.
//!
//! A rewrite record (`rewrites/<name>.yaml`) holds a match, the names it
//! binds, one-atom conditions, and what it produces — always a spec patch.
//! [`records`] reads them; [`enumerate`] matches them against an IR and
//! keeps a candidate only when every condition [`Verdict::Holds`] (an
//! unknown value never does); [`apply`] lays a patch over the catalogue, in
//! memory, by RFC 7386 (`pact_loader::serving::ladder::merge_patch`).
//! Nothing here computes a value: a `bind:<name>` is replaced by the bound
//! value, as it is.

use std::collections::BTreeMap;

use pact_control::observed::MetricSample;
use pact_doc::Node;
use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::json::digest_of;
use serde_json::{Value, json};

use crate::Refusal;
use crate::ir::{Ir, Level, Obligation};

mod apply;
mod enumerate;
mod fixtures;
mod records;

/// How a condition compares (one atom: exactly one of these).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compare {
    MoreThan(String),
    LessThan(String),
    Is(String),
    Present(bool),
}

impl Compare {
    /// `more-than`, `less-than`, `is`, `present`: the schema's field names.
    pub fn word(&self) -> &'static str {
        match self {
            Compare::MoreThan(_) => "more-than",
            Compare::LessThan(_) => "less-than",
            Compare::Is(_) => "is",
            Compare::Present(_) => "present",
        }
    }
}

/// One `applies-when` atom, over a record fact or a named metric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    pub fact: Option<String>,
    pub metric: Option<String>,
    pub statistic: Option<String>,
    pub at: Option<String>,
    pub over: Option<String>,
    pub compare: Compare,
}

impl Condition {
    /// The atom as written, for `assumes` and reports:
    /// `metric batch-size percentile p50 over 1h more-than 128`.
    pub fn text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(f) = &self.fact {
            parts.push(format!("fact {f}"));
        }
        if let Some(m) = &self.metric {
            parts.push(format!("metric {m}"));
        }
        for v in [&self.statistic, &self.at].into_iter().flatten() {
            parts.push(v.clone());
        }
        if let Some(o) = &self.over {
            parts.push(format!("over {o}"));
        }
        let value = match &self.compare {
            Compare::MoreThan(v) | Compare::LessThan(v) | Compare::Is(v) => v.clone(),
            Compare::Present(b) => if *b { "yes" } else { "no" }.to_string(),
        };
        parts.push(format!("{} {value}", self.compare.word()));
        parts.join(" ")
    }
}

/// Whether one condition holds. `Unknown` never passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Holds,
    Fails,
    Unknown { why: String },
}

impl Verdict {
    pub fn word(&self) -> &'static str {
        match self {
            Verdict::Holds => "holds",
            Verdict::Fails => "fails",
            Verdict::Unknown { .. } => "unknown",
        }
    }
}

/// What a patch is written into (`kernels.proposal-targets`, the schema's
/// `rewrite-produces.into`). Named as the plan names it; it shadows the
/// prelude's `Into` only where it is imported by name, and `.into()` still
/// resolves (measured).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Into {
    Deployment,
    Record,
    Binding,
    Workspace,
}

impl Into {
    pub const ALL: [Into; 4] = [Into::Deployment, Into::Record, Into::Binding, Into::Workspace];
    pub const WORDS: &'static [&'static str] = &["deployment", "record", "binding", "workspace"];

    pub fn word(self) -> &'static str {
        match self {
            Into::Deployment => "deployment",
            Into::Record => "record",
            Into::Binding => "binding",
            Into::Workspace => "workspace",
        }
    }

    pub fn from_word(word: &str) -> Option<Into> {
        Into::ALL.into_iter().find(|i| i.word() == word.trim())
    }
}

/// A spec patch: RFC 7386 over its target, with a digest over
/// `{into, target, body}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Patch {
    pub into: Into,
    /// A deployment's name, `<subject>/<name>` of a record, a binding's name,
    /// or a workspace's name.
    pub target: String,
    pub body: Value,
    /// `sha256:` over [`Patch::content`].
    pub digest: String,
}

impl Patch {
    /// A patch with its digest worked out.
    pub fn new(into: Into, target: impl std::convert::Into<String>, body: Value) -> Patch {
        let target: String = target.into();
        let digest = digest_of(&json!({"into": into.word(), "target": target, "body": body}));
        Patch { into, target, body, digest }
    }

    /// `{into, target, body}`, what the digest is over.
    pub fn content(&self) -> Value {
        json!({"into": self.into.word(), "target": self.target, "body": self.body})
    }

    /// `{into, target, body, digest}`.
    pub fn to_json(&self) -> Value {
        json!({"into": self.into.word(), "target": self.target, "body": self.body, "digest": self.digest})
    }
}

/// One rewrite record, read.
#[derive(Debug, Clone, PartialEq)]
pub struct RewriteRecord {
    pub name: String,
    /// `released`, `service` or `research` (a research rewrite is checked
    /// and never enumerated).
    pub status: String,
    /// The `matches:` group, as written.
    pub matches: Value,
    pub binds: BTreeMap<String, String>,
    pub applies_when: Vec<Condition>,
    /// The `produces:` group, as written.
    pub produces: Value,
    pub obligation: Obligation,
    pub meters: BTreeMap<String, String>,
    pub origin: BTreeMap<String, String>,
    pub decomposes: Option<String>,
    /// `(before, after)`.
    pub fixtures: Vec<(String, String)>,
}

/// Every rewrite record of the catalogue, sorted by name, and what does not
/// read (a record the checker would refuse is left out, with its refusal).
pub fn records(cat: &Catalogue) -> (Vec<RewriteRecord>, Vec<Refusal>) {
    records::records(cat)
}

/// One way a rewrite applies to one node.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// `<rewrite>@<node id>`.
    pub id: String,
    pub rewrite: String,
    pub node: String,
    pub level: Level,
    /// Bound name → the value it is bound to.
    pub bindings: BTreeMap<String, Value>,
    /// Each condition as written ([`Condition::text`]) and its verdict.
    pub conditions: Vec<(String, Verdict)>,
    pub patch: Patch,
    pub obligation: Obligation,
}

impl Candidate {
    /// `{id, rewrite, node, level, bindings, conditions, patch, obligation,
    /// within}`; conditions in the order written.
    pub fn to_json(&self) -> Value {
        let within = match self.obligation {
            Obligation::RefinesWithin(e) => Some(e),
            _ => None,
        };
        json!({
            "id": self.id,
            "rewrite": self.rewrite,
            "node": self.node,
            "level": self.level.word(),
            "bindings": self.bindings,
            "conditions": self.conditions.iter().map(|(c, v)| {
                let why = match v { Verdict::Unknown { why } => Some(why.clone()), _ => None };
                json!({"condition": c, "verdict": v.word(), "why": why})
            }).collect::<Vec<_>>(),
            "patch": self.patch.to_json(),
            "obligation": self.obligation.word(),
            "within": within,
        })
    }
}

/// Every candidate the catalogue's rewrite records give on `ir`, sorted by
/// id, one per (rewrite, node): a match whose every condition holds against
/// the record facts and `metrics`.
pub fn enumerate(ir: &Ir, cat: &Catalogue, metrics: &[MetricSample]) -> Vec<Candidate> {
    enumerate::enumerate(ir, cat, metrics)
}

/// The catalogue with `patch` laid over its target, in memory. A target that
/// does not exist is refused.
// The plan's signature (§3.4): a refusal is the render crate's type
// everywhere, and boxing it here alone would make this the one place it is
// read differently (as `pact_control::agent::realise` does, phases 3-4 D10).
#[allow(clippy::result_large_err)]
pub fn apply(catalogue: &Node, patch: &Patch) -> Result<Node, Refusal> {
    apply::apply(catalogue, patch)
}

// ---- S3 additions (phases 5-6); nothing above this line changed ----

/// A patch onto a deployment, record or binding the catalogue does not hold
/// ([`apply`]): a patch never creates the document it changes.
pub const A_PATCH_WHOSE_TARGET_IS_NOT_THERE: &str = "ir/a-patch-whose-target-is-not-there";

/// What one `fixtures:` pair of a rewrite record says ([`fixtures`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureVerdict {
    pub rewrite: String,
    pub before: String,
    pub after: String,
    /// The ids of the candidates this rewrite gives on `before`'s IR: a
    /// fixture holds only when there is exactly one.
    pub candidates: Vec<String>,
    /// The measured conditions taken to hold, as written ([`Condition::text`]):
    /// a fixture fixes the shape, not the load.
    pub assumed: Vec<String>,
    /// The one candidate's patch.
    pub patch: Option<Patch>,
    /// Why it does not hold, in order: the candidates, the patch, the
    /// patched catalogue's errors, then each node or hyperedge one IR holds
    /// and the other does not. Empty when it holds.
    pub differences: Vec<String>,
    pub holds: bool,
}

impl FixtureVerdict {
    /// `{rewrite, before, after, holds, candidates, assumed, patch,
    /// differences}`.
    pub fn to_json(&self) -> Value {
        json!({
            "rewrite": self.rewrite,
            "before": self.before,
            "after": self.after,
            "holds": self.holds,
            "candidates": self.candidates,
            "assumed": self.assumed,
            "patch": self.patch.as_ref().map(Patch::to_json),
            "differences": self.differences,
        })
    }
}

/// Every `fixtures:` pair of every rewrite of `checked` (research ones too),
/// held to the rewrite: `before`'s IR gives exactly one candidate of it, the
/// catalogue with its patch laid over checks clean (against `schema`, the
/// specification as read, and `builtin_models`, as `pact check` does), and
/// the patched `before`'s IR equals `after`'s modulo the deployment's name.
/// In record-name order, then in the order the pairs are written.
pub fn fixtures(checked: &pact_loader::serving::Checked, schema: &pact_schema::Schema, builtin_models: &str) -> Vec<FixtureVerdict> {
    fixtures::fixtures(checked, schema, builtin_models)
}

/// What tells two IRs apart modulo their deployments' names: each node or
/// hyperedge one holds more often than the other, compared by its content
/// without id, signature, provenance and legality, with each deployment's
/// name written `<d>` wherever it stands whole (in an id, a file, alone).
/// Empty when they are the same graph.
pub fn differences(a: &Ir, b: &Ir) -> Vec<String> {
    fixtures::differences(a, b)
}

/// The candidates of `records` alone on `ir`, read against `metrics` as
/// [`enumerate`] reads them, whatever the records' status — for a caller
/// holding one rewrite to an IR (a fixture, a test, a capture-size proposal).
pub fn enumerate_records(ir: &Ir, cat: &Catalogue, records: &[RewriteRecord], metrics: &[MetricSample]) -> Vec<Candidate> {
    enumerate::enumerate_with(ir, cat, records, metrics, enumerate::Load::Read)
}
