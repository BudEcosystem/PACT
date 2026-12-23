//! **Demand, derived** (docs/101 §5.1, §4.11d): what a workspace asks of a
//! model, read from the workspace and an eval trace and never authored —
//! the promises its agents imply, the sizes of its requests, how many turns
//! a session makes and the p95 gap between them, how much of each request
//! repeats the last, the rounds, what it requires and where its data may
//! go. The arrival rate is the host's to say, and is never invented here.
//!
//! Owner: slice S1. The foundation wrote the types, the trace format
//! ([`trace`]) and the stubs; S1 fills the bodies and owns every file of
//! this module but this one, adding public submodules only below the marker
//! at the end of this file.

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Value, json};

use crate::Refusal;

pub mod trace;
pub use trace::{Trace, TraceRun, TraceStep, read_trace};

/// A spread of values: the smallest, the typical (the median), the p95 and
/// the largest, over `samples` values.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spread {
    pub at_least: f64,
    pub typical: f64,
    pub p95: f64,
    pub at_most: f64,
    pub samples: u64,
}

impl Spread {
    pub fn to_json(&self) -> Value {
        json!({
            "at-least": self.at_least,
            "typical": self.typical,
            "p95": self.p95,
            "at-most": self.at_most,
            "samples": self.samples,
        })
    }
}

/// One shape of request, with its share of all requests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequestShape {
    pub share: f64,
    /// Tokens in.
    pub input: Spread,
    /// Tokens out.
    pub output: Spread,
    pub images: Option<Spread>,
    pub audio_seconds: Option<Spread>,
}

/// A session's turns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turns {
    pub per_session: Spread,
    /// Seconds between one request of a session and the next; its p95 is
    /// what `turns.gap` is written as.
    pub gap_seconds: Spread,
}

/// The input tokens a model is asked to read, without and with the reuse
/// of what repeats the request before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub input_without_reuse: u64,
    pub input_with_reuse: u64,
}

/// What one agent (or every agent bound to one model) of a workspace asks of
/// its model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Demand {
    pub workspace: String,
    /// The agent, when one was asked for.
    pub agent: Option<String>,
    /// The model the demand is of, as the workspace names it.
    pub model: String,
    /// Promise word → value (`first-reply-within: 1s`), in the words of a
    /// deployment's `promises:`.
    pub promises: BTreeMap<String, String>,
    /// The promise words that came from a `feel:` row of
    /// `spec/serving-fit.yaml` rather than from a length the agent wrote.
    pub implied: Vec<String>,
    pub requests: Vec<RequestShape>,
    pub turns: Option<Turns>,
    /// Tokens at the start of a request that repeat the one before.
    pub reuse: Option<Spread>,
    /// `<work>.<quantity>` → that quantity's load per request with the round
    /// repeated `at-most` times (every figure multiplied); filled against a
    /// deployment by [`against::rounds`].
    pub rounds: BTreeMap<String, Spread>,
    /// What the model must be able to do (`needs:` words), word → value.
    pub requirements: BTreeMap<String, String>,
    /// Where its data may go (`data-stays-in:`), when it says.
    pub residency: Option<String>,
    pub totals: Totals,
    /// Always `host's`: how often requests arrive is the host's to say.
    pub volume: String,
    pub refusals: Vec<Refusal>,
}

impl Demand {
    /// Keys in one order, every list sorted.
    pub fn to_json(&self) -> Value {
        let mut implied = self.implied.clone();
        implied.sort();
        json!({
            "workspace": self.workspace,
            "agent": self.agent,
            "model": self.model,
            "promises": self.promises,
            "implied": implied,
            "requests": self.requests.iter().map(|r| json!({
                "share": r.share,
                "in": r.input.to_json(),
                "out": r.output.to_json(),
                "images": r.images.as_ref().map(Spread::to_json),
                "audio-seconds": r.audio_seconds.as_ref().map(Spread::to_json),
            })).collect::<Vec<_>>(),
            "turns": self.turns.as_ref().map(|t| json!({
                "per-session": t.per_session.to_json(),
                "gap-seconds": t.gap_seconds.to_json(),
            })),
            "reuse": self.reuse.as_ref().map(Spread::to_json),
            "rounds": self.rounds.iter().map(|(w, s)| (w.clone(), s.to_json())).collect::<serde_json::Map<_, _>>(),
            "requirements": self.requirements,
            "residency": self.residency,
            "totals": {
                "input-without-reuse": self.totals.input_without_reuse,
                "input-with-reuse": self.totals.input_with_reuse,
            },
            "volume": self.volume,
            "refusals": crate::change::refusals_json(&self.refusals),
        })
    }
}

/// One kept cache of a deployment, compared with the demand's gap between
/// turns (docs/101 §5.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CacheComparison {
    pub keep: String,
    /// `forgets.after`, as written.
    pub forgets_after: Option<String>,
    /// The demand's p95 gap, as a length of time.
    pub gap_p95: Option<String>,
    /// `pact_loader::serving::demand::cache_holds`; `None` when either is
    /// unknown.
    pub holds: Option<bool>,
    /// `(tier, time to read the shared prefix back)` for each tier; `None`
    /// when the tier's `reads-at`, the engine keep token's `per-token` or the
    /// demand's reuse is unknown.
    pub tiers: Vec<(String, Option<String>)>,
    /// What `figures::prefix_reuse` reads off the deployment.
    pub prefix_reuse: String,
    pub says: String,
}

/// What `workspace` (loaded clean) asks of its models, from `trace`, for
/// `agent` or for every agent.
///
/// [`derive::derive_all`] gives each demand with what could not be measured
/// and why, the mean gap (printed only), the run count and `steps-at-most`.
pub fn derive(workspace: &Node, trace: Option<&Trace>, agent: Option<&str>) -> Result<Vec<Demand>, Vec<Refusal>> {
    derive::derive(workspace, trace, agent)
}

/// Each kept cache of `rd` against the gap between `demand`'s turns.
///
/// With the catalogue `rd` was compiled from, [`cache::compare`] also gives
/// each tier's time to read the shared prefix back.
pub fn compare_cache(demand: &Demand, rd: &ResolvedDeployment) -> Vec<CacheComparison> {
    cache::compare_cache(demand, rd)
}

/// `deployments/<d>/expects.yaml` for `demand`, keeping the host's
/// `arrivals:` when it wrote one.
///
/// [`expects::yaml`] also names the workspace's digest in the header.
pub fn expects_yaml(demand: &Demand, host_arrivals: Option<&Node>) -> String {
    expects::expects_yaml(demand, host_arrivals)
}

// ---- S1 submodules ----
pub mod against;
pub mod cache;
pub mod derive;
pub mod expects;
pub mod spread;
