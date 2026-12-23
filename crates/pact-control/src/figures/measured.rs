//! One `measurements/<deployment>.yaml` record, read for publishing and
//! binding (docs/101 §5.2, docs/26 §6a).

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::{Catalogue, text_of};
use serde_json::{Value, json};

use super::curve::Curve;

/// The rule a measurement that publishes and names no harness or sample
/// size is refused under, as the checker refuses it.
pub const UNMEASURED: &str = "serving/a-published-figure-with-no-measurement";

/// The fields of a measurement that publish something; `prefix-reuse: none`
/// claims nothing, as the checker reads it.
const PUBLISHING: &[&str] = &[
    "input-seconds",
    "output-per-second",
    "per-class",
    "prefix-reuse",
    "throughput",
    "queued-for",
    "error-rate",
    "cache-hit-rate",
    "acceptance-rate",
    "served-window",
];

/// Whether the measurement `m` (read from `file`) was taken at the revision
/// whose digest is `spec`: its `revision:` is that digest, or its first
/// twelve (or more) hex digits. One keyed to another revision — the
/// deployment changed since, or a patch is being weighed — or to none is
/// attached to no figure of this one (docs/102 §7.2: a measurement attaches
/// by what it was taken on, never by the deployment's name alone). `Err`
/// says which.
pub fn taken_at(m: &Node, file: &str, spec: &str) -> Result<(), String> {
    let hex = |d: &str| d.trim().strip_prefix("sha256:").unwrap_or(d.trim()).to_ascii_lowercase();
    match m.get("revision").and_then(text_of) {
        None => Err(format!("{file} names no revision it was measured at (`revision:`), so it is attached to none")),
        Some(r) if hex(&r).len() >= 12 && hex(spec).starts_with(&hex(&r)) => Ok(()),
        Some(r) => Err(format!("{file} was measured at the revision {r}, and this one is {spec}: nobody measured it")),
    }
}

/// A measurement record, read.
#[derive(Debug, Clone)]
pub struct Measured<'a> {
    pub deployment: String,
    pub node: &'a Node,
    pub harness: Option<String>,
    pub sample_size: Option<u64>,
    pub date: Option<String>,
    pub input_seconds: Option<Curve>,
    pub output_per_second: Option<Curve>,
    pub concurrency: Option<u64>,
    /// Which share of requests its figures hold for (`statistic:`, a
    /// percentile), as written; `None` when it says none, and then no
    /// figure of it keeps a promise (D12).
    pub statistic: Option<String>,
    /// Quantity (or `requests`) → how many a second.
    pub throughput: BTreeMap<String, f64>,
    pub served_window: Option<u64>,
}

impl<'a> Measured<'a> {
    /// The measurement of `deployment`, when the catalogue has one.
    pub fn of(cat: &Catalogue<'a>, deployment: &str) -> Option<Measured<'a>> {
        let node = cat.measurement(deployment)?;
        let prov = node.get("provenance");
        let text = |n: Option<&Node>, k: &str| n.and_then(|n| n.get(k)).and_then(text_of);
        let count = |k: &str| node.get(k).and_then(text_of).and_then(|t| t.parse::<u64>().ok());
        let throughput = node
            .get("throughput")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
            .filter_map(|(k, e)| Some((k.clone(), text_of(&e.node)?.parse::<f64>().ok().filter(|v| *v > 0.0)?)))
            .collect();
        Some(Measured {
            deployment: deployment.to_string(),
            node,
            harness: text(prov, "harness").filter(|h| !h.trim().is_empty()),
            sample_size: text(prov, "sample-size").and_then(|t| t.parse::<u64>().ok()),
            date: text(prov, "date"),
            input_seconds: Curve::read(node.get("input-seconds")),
            output_per_second: Curve::read(node.get("output-per-second")),
            concurrency: count("driven-at-concurrency"),
            statistic: node.get("statistic").and_then(text_of).filter(|w| !w.is_empty()),
            throughput,
            served_window: count("served-window"),
        })
    }

    /// The file it is read from, catalogue-relative.
    pub fn file(&self) -> String {
        format!("measurements/{}.yaml", self.deployment)
    }

    /// [`taken_at`] of this record.
    pub fn taken_at(&self, spec: &str) -> Result<(), String> {
        taken_at(self.node, &self.file(), spec)
    }

    /// Whether it says how it was measured: a harness and a sample size.
    /// One that does not publishes nothing.
    pub fn names_its_measurement(&self) -> bool {
        self.harness.is_some() && self.sample_size.is_some()
    }

    /// Whether it writes any figure at all.
    pub fn writes_figures(&self) -> bool {
        PUBLISHING.iter().any(|f| match self.node.get(f) {
            None => false,
            Some(v) => text_of(v).as_deref() != Some("none"),
        })
    }

    /// Where every figure it publishes came from, and which share of
    /// requests it holds for (`statistic`, `null` when the record says
    /// none).
    pub fn provenance(&self) -> Value {
        json!({
            "source": self.file(),
            "harness": self.harness,
            "sample-size": self.sample_size,
            "date": self.date,
            "statistic": self.statistic,
        })
    }

    /// A published figure: `value` with this record's provenance.
    pub fn figure(&self, value: String) -> Value {
        json!({"value": value, "provenance": self.provenance()})
    }

    /// The refusal of a record that publishes figures and does not say how
    /// they were measured.
    pub fn refusal(&self) -> crate::Refusal {
        let missing: Vec<&str> = [("harness", self.harness.is_none()), ("sample-size", self.sample_size.is_none())]
            .into_iter()
            .filter(|(_, m)| *m)
            .map(|(f, _)| f)
            .collect();
        crate::Refusal::new(
            UNMEASURED,
            format!("`{}` publishes figures and does not say how they were measured", self.file()),
            "a harness and a sample size under `provenance:`",
            format!("it has no {}, so nothing of it is published", missing.join(" and no ")),
            "Say how it was measured — `harness:` and `sample-size:` under `provenance:` — or take \
             out each figure nobody measured: a figure left out is unknown.",
        )
        .on("provenance")
        .at(self.file())
    }
}
