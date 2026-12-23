//! **The optimiser interface** (docs/102 §7.5 second half; plan §4.4).
//!
//! Owner: slice S4. The foundation wrote the types and signatures below and
//! the ledger's strict reader ([`read_ledger`], complete); S4 fills the other
//! bodies in the submodules and may ADD public items here, but never changes
//! or removes one the foundation wrote.
//!
//! `enumerate → propose → evaluate → accept`, as data: [`propose`] ranks
//! candidates by a typed [`Objective`] into [`Proposal`]s (a spec patch with
//! its base, predicted figures that name their model and are never figures,
//! what it assumes, who merges it); [`evaluate`] gives its cost, transition,
//! measure plan and gate; [`accept`] lands it only by compare-and-swap on
//! the base and returns the patched document as data — it never writes. The
//! [`Ledger`] backs a rejected or rolled-back patch off.

use std::collections::BTreeMap;

use pact_control::Tick;
use pact_diag::Diagnostic;
use pact_doc::Node;
use pact_loader::serving::Catalogue;
use serde_json::{Value, json};

use crate::Refusal;
use crate::ir::{DemandVector, Ir, Key, Level, Reads};
use crate::rewrite::{Candidate, Patch};

mod accept;
mod compiled;
mod evaluate;
mod fields;
mod ledger;
mod propose;
mod targets;
pub use targets::may_auto_accept;
#[cfg(test)]
mod tests;

/// One term of an objective: `cost`, `energy`, `devices`, or
/// `latency:<promise word>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Term {
    Cost,
    Energy,
    Devices,
    Latency(String),
}

impl Term {
    /// The words of the first three; a latency term is `latency:<word>`.
    pub const WORDS: &'static [&'static str] = &["cost", "energy", "devices"];

    pub fn word(&self) -> String {
        match self {
            Term::Cost => "cost".to_string(),
            Term::Energy => "energy".to_string(),
            Term::Devices => "devices".to_string(),
            Term::Latency(w) => format!("latency:{w}"),
        }
    }

    /// `cost`, `energy`, `devices` or `latency:<word>` (a word with no
    /// operator in it); anything else does not read.
    pub fn from_word(word: &str) -> Option<Term> {
        match word.trim() {
            "cost" => Some(Term::Cost),
            "energy" => Some(Term::Energy),
            "devices" => Some(Term::Devices),
            other => {
                let w = other.strip_prefix("latency:")?;
                (!w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| Term::Latency(w.to_string()))
            }
        }
    }
}

/// What is minimised, in order; subject to the deployment's promises,
/// always.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Objective {
    pub minimise: Vec<Term>,
    /// Term word → weight, when given.
    pub weights: BTreeMap<String, f64>,
}

/// A predicted range for one term, naming the model that worked it out.
/// Never a figure: never published, never bound against.
#[derive(Debug, Clone, PartialEq)]
pub struct Prediction {
    pub term: String,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub unit: String,
    /// `<predictor>@<version>`.
    pub model: String,
    pub fidelity: String,
}

impl Prediction {
    pub fn to_json(&self) -> Value {
        json!({"term": self.term, "low": self.low, "high": self.high, "unit": self.unit, "model": self.model, "fidelity": self.fidelity})
    }
}

/// Who merges a proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergedBy {
    /// L0/L1: the agent's owner, of this workspace.
    AgentOwner { workspace: String },
    /// L2/L3 outside `tuned`/`free`: the owner of these fields.
    FieldOwner { paths: Vec<String> },
    /// L4–L6: the platform team.
    PlatformTeam,
    /// Accepted without a person: every path tuned or free.
    Auto,
}

impl MergedBy {
    pub fn word(&self) -> &'static str {
        match self {
            MergedBy::AgentOwner { .. } => "agent-owner",
            MergedBy::FieldOwner { .. } => "field-owner",
            MergedBy::PlatformTeam => "platform-team",
            MergedBy::Auto => "auto",
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            MergedBy::AgentOwner { workspace } => json!({"by": self.word(), "workspace": workspace}),
            MergedBy::FieldOwner { paths } => {
                let mut p = paths.clone();
                p.sort();
                json!({"by": self.word(), "paths": p})
            }
            MergedBy::PlatformTeam | MergedBy::Auto => json!({"by": self.word()}),
        }
    }
}

/// One proposal: a spec patch with its base.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// `<candidate id>#<patch digest 12 hex>@<base 12 hex>`: the base in it,
    /// so an id reviewed against one revision names no proposal of another.
    pub id: String,
    pub candidate: String,
    pub rewrite: String,
    pub level: Level,
    pub patch: Patch,
    /// The revision the patch was proposed against ([`Key::revision`] of the
    /// IR's key; for a binding or workspace patch, with the digest of the
    /// workspace it was made against as `inputs`).
    pub base: Key,
    pub predicted: Vec<Prediction>,
    pub fidelity: String,
    /// The `applies-when` atoms as written, and the record facts the binds
    /// read.
    pub assumes: Vec<String>,
    pub merged_by: MergedBy,
    pub auto_accept: bool,
    /// 1 for the best.
    pub rank: usize,
    /// The predicted improvement of the objective as a share, when known.
    pub worth: Option<f64>,
}

impl Proposal {
    /// `{id, rank, candidate, rewrite, level, patch, base, predicted,
    /// fidelity, assumes, merged-by, auto-accept, worth}`.
    pub fn to_json(&self) -> Value {
        let mut assumes = self.assumes.clone();
        assumes.sort();
        json!({
            "id": self.id,
            "rank": self.rank,
            "candidate": self.candidate,
            "rewrite": self.rewrite,
            "level": self.level.word(),
            "patch": self.patch.to_json(),
            "base": self.base.to_json(),
            "predicted": self.predicted.iter().map(Prediction::to_json).collect::<Vec<_>>(),
            "fidelity": self.fidelity,
            "assumes": assumes,
            "merged-by": self.merged_by.to_json(),
            "auto-accept": self.auto_accept,
            "worth": self.worth,
        })
    }
}

/// How a proposal would be measured: synthetic or consented traffic only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MeasurePlan {
    pub load: String,
    pub harness: Option<String>,
    pub samples: u64,
    /// `synthetic` or `consented`.
    pub traffic: String,
}

impl MeasurePlan {
    pub fn to_json(&self) -> Value {
        json!({"load": self.load, "harness": self.harness, "samples": self.samples, "traffic": self.traffic})
    }
}

/// What a proposal would cost and need.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    pub proposal: String,
    pub cost: DemandVector,
    /// The change classes of the patched spec against the base.
    pub transition: Vec<String>,
    /// `full`, `smoke`, `none` or `person`.
    pub gate: String,
    pub dark: bool,
    pub measure: MeasurePlan,
    pub refusals: Vec<Refusal>,
}

impl Evaluation {
    pub fn to_json(&self) -> Value {
        let mut transition = self.transition.clone();
        transition.sort();
        transition.dedup();
        json!({
            "proposal": self.proposal,
            "cost": self.cost.to_json(),
            "transition": transition,
            "gate": self.gate,
            "dark": self.dark,
            "measure": self.measure.to_json(),
            "refusals": pact_control::change::refusals_json(&self.refusals),
        })
    }
}

/// What `accept` came to. Never a write: the patched document is data.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The head was the base: landed.
    Accepted { base: Key, document: String, spec: String },
    /// The head had moved, and a three-way merge on tuned/free paths only
    /// landed it on the head.
    MergedOnto { head: Key, document: String, spec: String },
    /// A person must merge it.
    NeedsOwner { merged_by: MergedBy, paths: Vec<String> },
    /// Propose again against the head (or after the back-off).
    ProposeAgain { why: String },
    Refused(Refusal),
}

impl Outcome {
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Accepted { .. } => "accepted",
            Outcome::MergedOnto { .. } => "merged-onto",
            Outcome::NeedsOwner { .. } => "needs-owner",
            Outcome::ProposeAgain { .. } => "propose-again",
            Outcome::Refused(_) => "refused",
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Outcome::Accepted { base, document, spec } => {
                json!({"outcome": self.word(), "base": base.to_json(), "spec": spec, "document": document})
            }
            Outcome::MergedOnto { head, document, spec } => {
                json!({"outcome": self.word(), "head": head.to_json(), "spec": spec, "document": document})
            }
            Outcome::NeedsOwner { merged_by, paths } => {
                let mut p = paths.clone();
                p.sort();
                json!({"outcome": self.word(), "merged-by": merged_by.to_json(), "paths": p})
            }
            Outcome::ProposeAgain { why } => json!({"outcome": self.word(), "why": why}),
            Outcome::Refused(r) => json!({"outcome": self.word(), "refusal": r.to_json()}),
        }
    }
}

/// The version of the ledger file format this build reads and writes.
pub const LEDGER_VERSION: u32 = 1;

/// The rule a ledger that does not read is refused under.
pub const LEDGER_DOES_NOT_READ: &str = "cli/a-ledger-that-does-not-read";

/// A ledger entry's outcomes.
pub const LEDGER_OUTCOMES: &[&str] = &["rejected", "rolled-back", "accepted"];

/// One patch the ledger remembers, keyed by `(base, patch, load)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    /// The base as `<spec>@<lock>` ([`Key::text`]).
    pub base: String,
    /// The patch's digest.
    pub patch: String,
    /// The load envelope it was judged under.
    pub load: String,
    /// One of [`LEDGER_OUTCOMES`].
    pub outcome: String,
    pub at: Tick,
    /// How many times it was proposed and turned down; at least 1.
    pub attempts: u32,
}

impl LedgerEntry {
    pub fn to_json(&self) -> Value {
        json!({"base": self.base, "patch": self.patch, "load": self.load, "outcome": self.outcome, "at": self.at, "attempts": self.attempts})
    }
}

/// The proposal ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ledger {
    /// Sorted by base, patch, load, then time.
    pub entries: Vec<LedgerEntry>,
}

impl Ledger {
    /// The file this build writes: `{ledger-version, entries}`, read back
    /// equal by [`read_ledger`].
    pub fn to_json(&self) -> Value {
        json!({"ledger-version": LEDGER_VERSION, "entries": self.entries.iter().map(LedgerEntry::to_json).collect::<Vec<_>>()})
    }
}

/// Read a ledger from `text`, the contents of `file` (JSON or YAML),
/// strictly: kebab-case keys, `ledger-version: 1`, nothing it does not know,
/// every outcome one of [`LEDGER_OUTCOMES`], every `attempts` at least 1.
/// Entries are sorted on read. A file that does not read is one diagnostic,
/// [`LEDGER_DOES_NOT_READ`].
pub fn read_ledger(text: &str, file: &str) -> Result<Ledger, Vec<Diagnostic>> {
    ledger::read(text, file)
}

/// Rank `candidates` into proposals against `objective`, leaving out what the
/// ledger holds in back-off at `now` and what is not worth its owner's time.
pub fn propose(ir: &Ir, cat: &Catalogue, candidates: &[Candidate], objective: &Objective, ledger: &Ledger, now: Tick) -> Vec<Proposal> {
    propose::propose(ir, cat, candidates, objective, ledger, now)
}

/// What `proposal` would cost and need, from the patched catalogue
/// (`catalogue` is the whole catalogue node, as loaded).
pub fn evaluate(ir: &Ir, cat: &Catalogue, catalogue: &Node, proposal: &Proposal) -> Evaluation {
    evaluate::evaluate(ir, cat, catalogue, proposal)
}

/// What `accept` reads besides the proposal: the catalogue as it stands (its
/// `verdicts/` and `measurements/`).
#[derive(Clone, Copy)]
pub struct Evidence<'a> {
    pub catalogue: &'a Node,
    pub cat: Catalogue<'a>,
}

/// Land `proposal` on `head` by compare-and-swap against its base.
///
/// `evidence` is the catalogue as it stands. When the head is the base, the
/// proposal lands on it (`Accepted`) if it may be auto-accepted and its gate
/// is `none` or covered by a passing verdict, and otherwise goes to its
/// owner. When the head has moved, the base's fields are not at hand here,
/// so it is proposed again against the head; [`accept_onto`], given them,
/// may merge it onto the head instead. Never writes.
pub fn accept(proposal: &Proposal, head: &Key, evidence: &Evidence, ledger: &Ledger, now: Tick) -> Outcome {
    accept::accept(proposal, None, head, evidence, ledger, now)
}

/// Who merges a proposal at `level` written into `into`
/// (`spec/serving-ir.yaml` `proposal-targets:`).
pub fn target_of(level: Level, into: crate::rewrite::Into) -> MergedBy {
    targets::target_of(level, into)
}

fn reads() -> Reads {
    Reads::current("pact propose")
}

/// What `propose` admits before it reads an IR, with no catalogue at hand:
/// this build's namespaces alone.
pub const READS: fn() -> Reads = reads;

/// What `propose`, `evaluate` and `accept` admit of an IR of `cat`: this
/// build's namespaces and every plugin namespace the catalogue's
/// engine-plugin records register ([`Reads::with_plugins`]).
pub fn reads_of(cat: &Catalogue) -> Reads {
    Reads::with_plugins("pact propose", cat)
}

// ---------------------------------------------------------------------------
// Added by S4 (phases 5-6): the API beyond the foundation's.

/// The rule a patch that does not compile is refused under, in an
/// evaluation (the checker's own rule when it is a checker's error).
pub const A_PATCH_THAT_DOES_NOT_CHECK: &str = "ir/a-patch-that-does-not-check";

/// The rule a deployment patch is refused under, in an evaluation, when the
/// patched deployment is research (a research package, or a research
/// engine) and the base is not.
pub const A_PATCH_THAT_MAKES_IT_RESEARCH: &str = "ir/a-patch-that-makes-a-deployment-research";

/// One revision of a deployment as `accept` compares a base and a head: its
/// key and its fields table (path → value), with each `decided:` entry keyed
/// by the path it decides.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Revision {
    pub key: Key,
    pub deployment: String,
    pub fields: BTreeMap<String, Value>,
    pub decided: BTreeMap<String, Value>,
}

/// [`accept`], with the base's fields at hand: when the head has moved, a
/// three-way merge onto it — only when `evidence` is the catalogue at the
/// head, every path the patch writes is `tuned` or `free` there too, and no
/// path the head changed since `base` overlaps one it writes
/// (`MergedOnto`, gated as an `Accepted` one is); otherwise `ProposeAgain`,
/// naming the paths. `base` must be the proposal's base.
pub fn accept_onto(proposal: &Proposal, base: &Revision, head: &Key, evidence: &Evidence, ledger: &Ledger, now: Tick) -> Outcome {
    accept::accept(proposal, Some(base), head, evidence, ledger, now)
}

/// [`evaluate`] of each of `proposals`, in order, the base side (the
/// catalogue re-checked, each deployment compiled and its IR built) worked
/// out once for all of them. The same evaluations [`evaluate`] gives one by
/// one.
pub fn evaluate_all(ir: &Ir, cat: &Catalogue, catalogue: &Node, proposals: &[Proposal]) -> Vec<Evaluation> {
    evaluate::evaluate_all(ir, cat, catalogue, proposals)
}

/// Every leaf path a patch writes, dotted as the fields table writes paths,
/// sorted.
pub fn paths(patch: &Patch) -> Vec<String> {
    fields::paths(&patch.body)
}

/// The load envelope a deployment's proposals are judged under, the third
/// part of a ledger key: `sha256:` over its `revision.planned-for`, or
/// `unstated` when it plans for no load.
pub fn load_envelope(cat: &Catalogue, deployment: &str) -> String {
    cat.deployment(deployment)
        .and_then(|d| d.get("revision"))
        .and_then(|r| r.get("planned-for"))
        .map_or_else(|| "unstated".to_string(), |n| pact_loader::serving::resolved::json::digest_of(&n.to_json()))
}

/// The load envelope of a proposal's patch: its deployment's for a
/// deployment patch, `unstated` for any other (a binding, workspace or
/// record is judged under no load of its own).
pub fn load_of(cat: &Catalogue, patch: &Patch, deployment: &str) -> String {
    if patch.into == crate::rewrite::Into::Deployment {
        load_envelope(cat, compiled::deployment_of(patch, deployment))
    } else {
        "unstated".to_string()
    }
}

/// The least share of the objective a proposal must save to be put to its
/// owner: the deployment's `revision.worth-it-over`, else
/// `spec/serving-ir.yaml`'s `worth-it-over-default`.
pub fn worth_it_over(cat: &Catalogue, deployment: &str) -> f64 {
    cat.deployment(deployment)
        .and_then(|d| d.get("revision"))
        .and_then(|r| r.get("worth-it-over"))
        .and_then(pact_loader::serving::text_of)
        .and_then(|t| t.trim().parse::<f64>().ok())
        .or_else(crate::ir::worth_it_over_default)
        .unwrap_or(0.05)
}

/// Whether a prediction names one of the predictors `spec/serving-ir.yaml`
/// lists (`<name>@<version>`): nothing else predicts, and a prediction that
/// names none is never shown.
pub fn names_a_predictor(p: &Prediction) -> bool {
    crate::ir::predictors().iter().any(|r| r.model() == p.model.trim())
}

/// The ledger with `outcome` (rejected, rolled-back or accepted) recorded
/// for the proposal's `(base, patch digest, load)` at `now`. Pure: the
/// ledger given is not changed; the command line writes the result only
/// when told to.
pub fn record(ledger: &Ledger, proposal: &Proposal, load: &str, outcome: &str, now: Tick) -> Ledger {
    ledger::record(ledger, &proposal.base.text(), &proposal.patch.digest, load, outcome, now)
}

/// Until when the ledger holds the proposal back at `now` under `load`
/// (`None`: it does not).
pub fn held_until(ledger: &Ledger, proposal: &Proposal, load: &str, now: Tick) -> Option<Tick> {
    ledger::held_until(ledger, &proposal.base.text(), &proposal.patch.digest, load, now)
}

/// What an outcome records in the ledger: `accepted` for one that landed,
/// `rejected` for one refused; nothing for one that waits for a person or
/// is proposed again.
pub fn ledger_outcome(outcome: &Outcome) -> Option<&'static str> {
    match outcome {
        Outcome::Accepted { .. } | Outcome::MergedOnto { .. } => Some("accepted"),
        Outcome::Refused(_) => Some("rejected"),
        Outcome::NeedsOwner { .. } | Outcome::ProposeAgain { .. } => None,
    }
}

/// An objective from `--minimise` words, in order; a word that is no
/// [`Term`] is returned as the error.
pub fn objective(words: &[String]) -> Result<Objective, String> {
    let mut minimise = Vec::new();
    for w in words {
        let t = Term::from_word(w).ok_or_else(|| w.clone())?;
        if !minimise.contains(&t) {
            minimise.push(t);
        }
    }
    Ok(Objective { minimise, weights: BTreeMap::new() })
}

/// The digest of the workspace an IR's L0 is of, when it was built with
/// one: what a binding or workspace proposal's base names besides the
/// revision ([`Proposal::base`]'s `inputs`).
pub fn workspace_of_ir(ir: &Ir) -> Option<String> {
    propose::workspace_digest(ir)
}

/// [`Revision::to_json`]: `{key, deployment, fields, decided}`.
impl Revision {
    pub fn to_json(&self) -> Value {
        json!({"key": self.key.to_json(), "deployment": self.deployment, "fields": self.fields, "decided": self.decided})
    }
}
