//! **`pact plan`** (docs/101 §11 phase 5, §10 price 2; plan §4.5).
//!
//! Owner: slice S5. The foundation wrote the types and signature below; S5
//! fills the body in [`recommend`] and may ADD public items here, but never
//! changes or removes one the foundation wrote.
//!
//! A recommended deployment for a demand, composed from the catalogue's
//! packages and records and checked in memory: the winner's draft, and every
//! candidate that lost with why. It never binds ([`Recommendation::binds`] is
//! always `false`): no `served-by`, no binding, no measurement is written,
//! and every figure it shows is a prediction naming its model.

use std::collections::BTreeMap;

use pact_control::demand::Demand;
use pact_doc::Node;
use pact_schema::Schema;
use serde_json::{Value, json};

use crate::Refusal;
use crate::optimise::Prediction;

mod recommend;

/// What to favour (the schema's `serving-promise.prefer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Prefer {
    Cheapest,
    Fastest,
    Balanced,
}

impl Prefer {
    pub const ALL: [Prefer; 3] = [Prefer::Cheapest, Prefer::Fastest, Prefer::Balanced];
    pub const WORDS: &'static [&'static str] = &["cheapest", "fastest", "balanced"];

    pub fn word(self) -> &'static str {
        match self {
            Prefer::Cheapest => "cheapest",
            Prefer::Fastest => "fastest",
            Prefer::Balanced => "balanced",
        }
    }

    pub fn from_word(word: &str) -> Option<Prefer> {
        Prefer::ALL.into_iter().find(|p| p.word() == word.trim())
    }
}

/// What `pact plan` is asked.
pub struct PlanRequest<'a> {
    /// The catalogue, as loaded (not yet holding the draft).
    pub catalogue: &'a Node,
    pub schema: &'a Schema,
    pub builtin_models: &'a str,
    pub demand: &'a Demand,
    /// The catalogue row the deployment serves.
    pub model: String,
    /// Only this cluster, when given.
    pub cluster: Option<String>,
    pub prefer: Prefer,
}

/// One way of serving that was weighed.
#[derive(Debug, Clone, PartialEq)]
pub struct Considered {
    /// `<package>@<version>`.
    pub package: String,
    pub engine: String,
    pub cluster: String,
    /// The device class.
    pub class: String,
    /// Parallel axis → size.
    pub layout: BTreeMap<String, i64>,
    pub won: bool,
    /// Why it won or lost, in words.
    pub because: Vec<String>,
    /// The rule ids its check said, when it lost to one.
    pub rules: Vec<String>,
    pub predicted: Vec<Prediction>,
}

impl Considered {
    pub fn to_json(&self) -> Value {
        let mut rules = self.rules.clone();
        rules.sort();
        rules.dedup();
        json!({
            "package": self.package,
            "engine": self.engine,
            "cluster": self.cluster,
            "class": self.class,
            "layout": self.layout,
            "won": self.won,
            "because": self.because,
            "rules": rules,
            "predicted": self.predicted.iter().map(Prediction::to_json).collect::<Vec<_>>(),
        })
    }
}

/// What `pact plan` recommends.
#[derive(Debug, Clone, PartialEq)]
pub struct Recommendation {
    pub model: String,
    /// The index into `considered` of the winner; `None` when nothing fits.
    pub chosen: Option<usize>,
    /// The winner's `deployment.yaml` text.
    pub draft: Option<String>,
    /// Sorted by package, engine, cluster, class, layout.
    pub considered: Vec<Considered>,
    /// Always `false`: a plan never binds.
    pub binds: bool,
    pub refusals: Vec<Refusal>,
}

impl Recommendation {
    pub fn to_json(&self) -> Value {
        json!({
            "model": self.model,
            "chosen": self.chosen,
            "binds": self.binds,
            "draft": self.draft,
            "considered": self.considered.iter().map(Considered::to_json).collect::<Vec<_>>(),
            "refusals": pact_control::change::refusals_json(&self.refusals),
        })
    }
}

/// Recommend a deployment for `req`, never binding it.
pub fn recommend(req: &PlanRequest) -> Recommendation {
    recommend::recommend(req)
}

// ---- S5: added below the foundation's items (add only) ----

mod compose;
mod demand;

pub use compose::{shown_duration, shown_range};
pub use demand::{A_DEMAND_THAT_DOES_NOT_READ, read_demands};
pub use recommend::{A_CATALOGUE_THAT_DOES_NOT_CHECK, A_CLUSTER_WITH_NO_RECORD, A_DRAFT_THAT_DOES_NOT_CHECK, A_MODEL_WITH_NO_ROW};

/// The value a considered way of serving is named by under the draft's
/// `decided.uses.instead-of`: `<package>@<version> on <engine>, <class> of
/// <cluster> (tp <n>)`, shorter where it was lost before an engine or a
/// cluster was weighed.
pub fn value_of(c: &Considered) -> String {
    recommend::value(c)
}
