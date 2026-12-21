//! **The start-up ladder, walked** (docs/101 §4.11f): which rung of a
//! deployment's `if-it-will-not-start:` to try next when a member will not
//! start.
//!
//! Owner: slice S3.
//!
//! The ladder is read from the resolved deployment's fields table (the
//! compiler consumes `if-it-will-not-start` itself; it is one row whose value
//! is the whole list). `pact check` has already checked each rung as a whole
//! deployment, and that the last is `stock: yes`.
//!
//! **Which rung is next**, after `tried` rungs (indices `0..tried` are
//! spent) when `failed` failed — a start check of the cluster, or
//! `boot-failed:<name>`: the first rung at or after `tried` whose `when:`
//! names `failed`; else the stock rung, if it is not spent — the engine's own
//! defaults alone are the last thing to try whatever failed; else none, and
//! the member is reported as one that will not start.

use pact_loader::serving::resolved::ResolvedDeployment;

/// The deployment field the ladder is written in.
pub const FIELD: &str = "if-it-will-not-start";

/// One rung, as the planner reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rung {
    pub when: String,
    pub stock: bool,
    pub because: String,
}

fn yes(v: Option<&serde_json::Value>) -> bool {
    match v {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => s == "yes",
        _ => false,
    }
}

/// The ladder of `rd`, in order. Empty when it writes none.
pub fn ladder(rd: &ResolvedDeployment) -> Vec<Rung> {
    let Some(serde_json::Value::Array(rungs)) = rd.field(FIELD).map(|f| &f.value) else {
        return Vec::new();
    };
    rungs
        .iter()
        .map(|r| {
            let text = |k: &str| r.get(k).and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
            Rung {
                when: text("when"),
                stock: yes(r.get("stock")),
                because: text("because"),
            }
        })
        .collect()
}

/// The index of the next rung of `rd`'s ladder to try (see the module
/// notes); `None` when no rung is left for `failed`.
pub fn next_rung(rd: &ResolvedDeployment, failed: &str, tried: usize) -> Option<usize> {
    let rungs = ladder(rd);
    let left = || rungs.iter().enumerate().skip(tried);
    left()
        .find(|(_, r)| r.when == failed)
        .or_else(|| left().find(|(_, r)| r.stock))
        .map(|(i, _)| i)
}
