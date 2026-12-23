//! **Figures come up** (docs/101 §5.2, §4.11c, j, l, m): measurement records
//! published as a row's figures, each naming its harness and sample size;
//! prefix reuse read off the deployment; the resolver's binding of a demand
//! against measured rows (or naming one that would); prices and the cost to
//! serve. A prediction is never published as a figure.
//!
//! Owner: slice S4. The foundation wrote the types and the stubs; S4 fills
//! the bodies and may add private submodules, and public ones only below
//! the marker at the end of this file.
//!
//! Phases 5-6 (slice S9, D12): a measurement's `statistic` is read — on
//! every published figure's provenance and as `speed.statistic`, and by
//! [`bind`], which keeps a promise only on figures at the same or a higher
//! percentile ([`BindReport::provisional_on`]); a pool that sleeps when idle
//! is priced while serving; why a figure is unknown is said
//! ([`PublishedRow::unknown_because`]).

use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Value, json};

use crate::Refusal;
use crate::demand::Demand;

/// How far requests that share a start reuse it, as the deployment is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrefixReuse {
    Guaranteed,
    Opportunistic,
    None,
}

impl PrefixReuse {
    pub const ALL: [PrefixReuse; 3] = [PrefixReuse::Guaranteed, PrefixReuse::Opportunistic, PrefixReuse::None];
    /// The words `measurement.prefix-reuse` takes.
    pub const WORDS: &'static [&'static str] = &["guaranteed", "opportunistic", "none"];

    pub fn word(self) -> &'static str {
        match self {
            PrefixReuse::Guaranteed => "guaranteed",
            PrefixReuse::Opportunistic => "opportunistic",
            PrefixReuse::None => "none",
        }
    }
}

/// What `rd` guarantees of prefix reuse, and why: read off the deployment
/// ([`reuse`]); the checker reads the same function
/// (`pact_loader::serving::exposure::prefix_reuse`).
pub fn prefix_reuse(rd: &ResolvedDeployment) -> (PrefixReuse, String) {
    reuse::prefix_reuse(rd)
}

/// One catalogue row as published from a deployment's measurements.
#[derive(Debug, Clone, PartialEq)]
pub struct PublishedRow {
    pub model: String,
    pub served_by: Value,
    pub capabilities: Value,
    pub speed: Value,
    /// What callers are charged.
    pub cost: Value,
    /// What it costs the host to serve, never published as the price.
    pub cost_to_serve: Option<Value>,
    /// Figures nobody measured, by name, sorted.
    pub unknown: Vec<String>,
    pub refusals: Vec<Refusal>,
    /// Phase 6: why a figure of [`Self::unknown`] is unknown, where more
    /// can be said than that nobody measured it (`cost-to-serve` with no
    /// measured throughput; `speed.statistic` a measurement does not state).
    pub unknown_because: std::collections::BTreeMap<String, String>,
}

impl PublishedRow {
    /// Keys in one order, every list sorted.
    pub fn to_json(&self) -> Value {
        let mut unknown = self.unknown.clone();
        unknown.sort();
        json!({
            "model": self.model,
            "served-by": self.served_by,
            "capabilities": self.capabilities,
            "speed": self.speed,
            "cost": self.cost,
            "cost-to-serve": self.cost_to_serve,
            "unknown": unknown,
            "unknown-because": self.unknown_because,
            "refusals": crate::change::refusals_json(&self.refusals),
        })
    }
}

/// The rows `rd`'s measurements publish, one per model it serves.
pub fn publish(cat: &Catalogue, rd: &ResolvedDeployment) -> Vec<PublishedRow> {
    publish::publish(cat, rd)
}

/// Whether a demand binds to a row, against its measured figures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BindReport {
    pub agent: String,
    pub row: Option<String>,
    pub binds: bool,
    /// Bound on figures some of which are predictions or unknown.
    pub provisional: bool,
    pub pessimistic: Value,
    pub optimistic: Value,
    /// The promise words it is refused on, sorted.
    pub refused_on: Vec<String>,
    /// A row that would bind, when this one does not.
    pub would_bind: Option<String>,
    /// Phase 6 (D12): the promise words whose sum holds on figures held at
    /// a lower percentile than promised, at no stated one, or against a
    /// promise held at no percentile (`mean`) — never satisfied, so the
    /// verdict on each is provisional; sorted. Each verdict's `statistic`
    /// says which was measured and which promised.
    pub provisional_on: Vec<String>,
}

/// Bind `demand` against `row` of the catalogue; `row` is the demand's own
/// model when `None`.
pub fn bind(demand: &Demand, cat: &Catalogue, row: Option<&str>) -> BindReport {
    bind::bind(demand, cat, row)
}

// ---- S4 submodules ----
pub mod bill;
pub mod bind;
pub mod curve;
pub mod measured;
pub mod patch;
pub mod publish;
pub mod reuse;
pub use bind::report_json;
pub use measured::UNMEASURED;
pub use publish::{DEFAULT_QUOTA, WINDOW_SETTING};
