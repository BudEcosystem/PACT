//! **The named predictors** (D9; docs/101 §11 phase 5; plan §4.5).
//!
//! Owner: slice S5. The foundation wrote the signatures below; S5 fills the
//! bodies in [`predictors`] and may ADD public items here, but never changes
//! or removes one the foundation wrote.
//!
//! No trait and no registry: the predictors are a closed list read from
//! `spec/serving-ir.yaml` `predictors:` ([`crate::ir::predictors`]). Each
//! [`Prediction::model`] is `<predictor>@<version>`; a predictor that cannot
//! read an input says so (`low`/`high` unknown) rather than guessing. Nothing
//! else predicts, and a prediction is never a figure.

use pact_loader::serving::Catalogue;

use crate::ir::Ir;
use crate::optimise::{Prediction, Term};

mod predictors;
pub(crate) use predictors::layer_axes;

/// What the named predictors say of `ir` for each term.
pub fn predict(cat: &Catalogue, ir: &Ir, terms: &[Term]) -> Vec<Prediction> {
    predictors::predict(cat, ir, terms)
}

/// How each term moves from `before` to `after`, as predictions (for
/// `propose`).
pub fn delta(before: &Ir, after: &Ir, cat: &Catalogue, terms: &[Term]) -> Vec<Prediction> {
    predictors::delta(before, after, cat, terms)
}

// ---- S5: added below the foundation's signatures (add only) ----

pub use predictors::{Method, say};

/// The predictors this build has a method for, each `<name>@<version>`: one
/// closed list with `spec/serving-ir.yaml` `predictors:` (held equal by
/// `predict_the_methods_are_the_tables_rows`). A row is dispatched to its
/// method by this list ([`Method::of`]); nothing else names a predictor.
pub const METHODS: &[&str] = &["measured-elsewhere@1", "memory-bandwidth-bound@1"];

/// The figures every predictor reads the lengths of time in.
pub const SECONDS: &str = "s";

/// One pool of what is predicted: what it runs on, read from a deployment
/// (or a draft), never from a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSubject {
    pub name: String,
    pub engine: String,
    /// The catalogue rows it loads.
    pub models: Vec<String>,
    /// The first device class it asks for.
    pub class: Option<String>,
    /// `unit.parallel`: each axis the pool splits on, and how many ways.
    pub layout: std::collections::BTreeMap<String, i64>,
    /// Whether it runs a work whose kind its engine's record says streams
    /// `tokens` (so `per-word-under` is a figure of it).
    pub streams: bool,
}

/// The prompt lengths a prediction is read at, in tokens, as the binding
/// reads a demand (`pact_control::figures::bind`): the first reply at the p95
/// prompt, the time between words at the largest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prompts {
    pub p95: f64,
    pub largest: f64,
}

/// What is predicted: a deployment (or a draft of one), its pools, the
/// packages it uses and the prompts it is asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Subject {
    /// The deployment's name — a draft's for `pact plan`. A measurement of
    /// this deployment is never copied as one taken elsewhere.
    pub deployment: String,
    pub cluster: String,
    /// `<package>@<version>` of each `uses:` line, sorted.
    pub packages: Vec<String>,
    /// Its own pools (not one marked `outside: yes`), by name.
    pub pools: Vec<PoolSubject>,
    pub prompts: Option<Prompts>,
}

impl Subject {
    /// The subject of `node`, a merged deployment of `cat` named `name`.
    pub fn of_deployment(cat: &Catalogue, name: &str, node: &pact_doc::Node, prompts: Option<Prompts>) -> Subject {
        predictors::subject_of(cat, name, node, prompts)
    }

    /// The subject of `ir`: its deployment as `cat` holds it, with what the
    /// IR's pool and unit nodes say laid over it (an `engine`, `models`,
    /// `runs-on.devices` or `parallel.<axis>` attribute), so a patched IR is
    /// predicted as patched. `None` when neither says anything.
    pub fn of_ir(cat: &Catalogue, ir: &Ir) -> Option<Subject> {
        predictors::subject_of_ir(cat, ir)
    }

    /// The engines of its pools, sorted, once.
    pub fn engines(&self) -> Vec<String> {
        let mut v: Vec<String> = self.pools.iter().map(|p| p.engine.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The device classes of its pools, sorted, once.
    pub fn classes(&self) -> Vec<String> {
        let mut v: Vec<String> = self.pools.iter().filter_map(|p| p.class.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The rows its pools load, sorted, once.
    pub fn models(&self) -> Vec<String> {
        let mut v: Vec<String> = self.pools.iter().flat_map(|p| p.models.clone()).collect();
        v.sort();
        v.dedup();
        v
    }
}

/// The prompts of a demand: the largest p95 (or typical) prompt of its
/// request shapes, and the largest prompt it sends. `None` when it measured
/// no request.
pub fn prompts_of_demand(demand: &pact_control::demand::Demand) -> Option<Prompts> {
    predictors::prompts_of_demand(demand)
}

/// What one predictor said of one term: the prediction, and in words where
/// it came from (`from`) or why it could not say (`why`, with `low` and
/// `high` unknown). A predictor never guesses an input it reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub prediction: Prediction,
    /// The inputs it was worked out from, in words, when it was.
    pub from: Option<String>,
    /// Why it is unknown, when it is.
    pub why: Option<String>,
}

impl Said {
    /// `{prediction, from, why}`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"prediction": self.prediction.to_json(), "from": self.from, "why": self.why})
    }
}
