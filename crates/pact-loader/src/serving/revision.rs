//! **A revision's own plan, checked statically** (docs/102 §8.2–§8.5): the
//! half of the planner's rules that can be held before anything runs.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-ramp-that-does-not-climb` | `revision.ramp` holds a share outside (0, 1], is not strictly increasing, or does not end at 1 |
//! | `serving/samples-with-nothing-to-read` (warning) | `at-least-samples` is written and `holds-if` is not: a sample floor with no condition to read |
//! | `serving/a-restore-that-does-not-read` | `restores` does not read as `<revision>@sha256:<64 lowercase hex digits>` |
//! | `serving/a-hold-on-an-unknown-value` | a `holds-if` key is neither a metric an engine of the deployment's pools lists (`metrics:`), nor a promise word (`serving-promise`), nor a measured value (`measurement`); a `kept: yes` condition over a word the deployment does not promise |
//! | `serving/a-hold-condition-that-does-not-read` | `less-than`/`more-than` reads as no number, share (`1%`) or length of time; `percentile` without `at`, or `at` with another statistic |
//! | `serving/a-previous-revision-kept-shorter-than-its-detection` (warning) | `keeps-previous-for` is written shorter than the longest `holds-if.over`: the previous revision (and the mirror's copy of its artefacts) would be gone before the gate could see a regression |
//!
//! `keeps-previous-for` left out defaults to the gate's detection horizon —
//! the longest `holds-if.over` plus the longest window of an observed
//! sample a hold reads (`pact-control`'s `change::keep`). Before anything
//! runs no sample is known, so the least a written value may be is the
//! first term. With no `holds-if` there is nothing to detect: no default,
//! and no warning.
//!
//! The words a key may be are read from the records and the schema, never
//! typed here. The run-time half — a shift before its dark gate, before the
//! verify of what it routes to, holds that never pass on unknown values — is
//! the planner's (`pact-control`'s `change::dag`, `change::holds`).
//!
//! Owner: slice S7.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Node, Value};

use super::{Catalogue, Merged, span_of, text_of};

const RAMP: &str = "serving/a-ramp-that-does-not-climb";
const SAMPLES: &str = "serving/samples-with-nothing-to-read";
const RESTORE: &str = "serving/a-restore-that-does-not-read";
const UNKNOWN: &str = "serving/a-hold-on-an-unknown-value";
const UNREAD: &str = "serving/a-hold-condition-that-does-not-read";
/// The rule a `keeps-previous-for` written shorter than the gate's
/// detection horizon (as far as it is known before anything runs) warns
/// under.
pub const KEPT_SHORTER: &str = "serving/a-previous-revision-kept-shorter-than-its-detection";

/// Whether `restores` reads as `<revision>@sha256:<64 lowercase hex>`.
pub fn restores_reads(restores: &str) -> bool {
    let Some((rev, digest)) = restores.trim().rsplit_once('@') else {
        return false;
    };
    let Some(hex) = digest.strip_prefix("sha256:") else {
        return false;
    };
    !rev.trim().is_empty() && hex.len() == 64 && hex.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// A length of time as the specification reads one, in milliseconds.
fn millis(written: &str) -> Option<u64> {
    let node = Node::str(written.trim(), Span::whole_file("a length of time"));
    match pact_schema::coerce::check(&node, &pact_schema::Ty::Duration) {
        Some(pact_schema::coerce::Coerced::Duration(ms)) => Some(ms),
        _ => None,
    }
}

/// The detection horizon as far as it is known before anything runs: the
/// longest `over` of `holds-if`, as written; `None` with no `holds-if` or no
/// `over` that reads.
pub fn static_horizon(rev: &Node) -> Option<(u64, String)> {
    let conditions = rev.get("holds-if").and_then(Node::as_map)?;
    conditions
        .iter()
        .filter_map(|(_, c)| {
            let w = c.node.get("over").and_then(text_of)?;
            Some((millis(&w)?, w))
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
}

fn kept_shorter(m: &Merged, rev: &Node, span: &dyn Fn(&str) -> Span, diags: &mut Diagnostics) {
    let Some(written) = rev.get("keeps-previous-for").and_then(text_of) else {
        return;
    };
    let (Some(kept), Some((horizon, over))) = (millis(&written), static_horizon(rev)) else {
        return;
    };
    if kept >= horizon {
        return;
    }
    diags.push(Diagnostic::warning(
        KEPT_SHORTER,
        span("revision.keeps-previous-for"),
        format!(
            "'{}' keeps its previous revision {written} after the last shift, and its holds watch for {over}: the previous revision, and the mirror's copy of its artefacts, would be gone before a regression could be seen.",
            m.name
        ),
        format!("Write `keeps-previous-for` of at least {over} (the longest `holds-if.over`; the planner adds the slowest signal it reads), or leave it out to keep the previous revision for the gate's detection horizon."),
    ));
}

/// Whether a threshold reads: a number, a share (`1%`) or a length of time.
pub fn threshold_reads(written: &str) -> bool {
    let t = written.trim();
    if let Some(p) = t.strip_suffix('%') {
        return p.trim().parse::<f64>().is_ok();
    }
    if t.parse::<f64>().is_ok() {
        return true;
    }
    let node = Node::str(t, Span::whole_file("a threshold"));
    matches!(
        pact_schema::coerce::check(&node, &pact_schema::Ty::Duration),
        Some(pact_schema::coerce::Coerced::Duration(_))
    )
}

fn number(n: &Node) -> Option<f64> {
    match &n.value {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn field_names(cat: &Catalogue, group: &str) -> BTreeSet<String> {
    cat.schema.group(group).map(|g| g.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default()
}

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let promise_words = field_names(cat, "serving-promise");
    let measured = field_names(cat, "measurement");
    for m in merged {
        let Some(rev) = m.node.get("revision") else {
            continue;
        };
        let span = |path: &str| span_of(&m.node, path).unwrap_or_else(|| rev.span.clone());
        ramp(m, rev, &span, diags);
        if rev.get("at-least-samples").is_some() && rev.get("holds-if").and_then(Node::as_map).is_none_or(|h| h.is_empty()) {
            diags.push(Diagnostic::warning(
                SAMPLES,
                span("revision.at-least-samples"),
                format!(
                    "'{}' asks each step of its change to see `at-least-samples`, and says nothing in `holds-if:` for the samples to be read against.",
                    m.name
                ),
                "Write the conditions a step must keep under `revision.holds-if`, or remove `at-least-samples`.".to_string(),
            ));
        }
        if let Some(r) = rev.get("restores").and_then(text_of)
            && !restores_reads(&r)
        {
            diags.push(Diagnostic::error(
                RESTORE,
                span("revision.restores"),
                format!("`restores: {r}` does not read as a revision and its lock digest."),
                "Write `<revision>@sha256:<64 hex digits>`: the revision's label (or deployment digest) and the lock digest `pact check --lock` wrote for it.".to_string(),
            ));
        }
        holds(cat, m, rev, &promise_words, &measured, &span, diags);
        kept_shorter(m, rev, &span, diags);
    }
}

fn ramp(m: &Merged, rev: &Node, span: &dyn Fn(&str) -> Span, diags: &mut Diagnostics) {
    let Some(items) = rev.get("ramp").and_then(Node::as_list) else {
        return;
    };
    let steps: Vec<Option<f64>> = items.iter().map(number).collect();
    let mut wrong = Vec::new();
    if steps.iter().any(|s| s.is_none_or(|x| x <= 0.0 || x > 1.0)) {
        wrong.push("a share outside 0 (excluded) to 1".to_string());
    }
    let read: Vec<f64> = steps.iter().flatten().copied().collect();
    if read.windows(2).any(|w| w[1] <= w[0]) {
        wrong.push("a share no larger than the one before it".to_string());
    }
    if read.last().is_none_or(|x| (*x - 1.0).abs() > 1e-9) {
        wrong.push("a last step that is not 1".to_string());
    }
    if wrong.is_empty() {
        return;
    }
    let written: Vec<String> = items.iter().filter_map(text_of).collect();
    diags.push(Diagnostic::error(
        RAMP,
        span("revision.ramp"),
        format!("The ramp of '{}', [{}], has {}.", m.name, written.join(", "), wrong.join(", and ")),
        "Write the shares of traffic moved one step at a time, each larger than the last, ending at 1 — `[0.01, 0.1, 0.5, 1]`.".to_string(),
    ));
}

fn holds(cat: &Catalogue, m: &Merged, rev: &Node, promise_words: &BTreeSet<String>, measured: &BTreeSet<String>, span: &dyn Fn(&str) -> Span, diags: &mut Diagnostics) {
    let Some(conditions) = rev.get("holds-if").and_then(Node::as_map) else {
        return;
    };
    let mut metrics: BTreeSet<String> = BTreeSet::new();
    for (_, pool) in m.node.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let Some(engine) = pool.node.get("engine").and_then(text_of) else {
            continue;
        };
        if let Some(listed) = cat.engine(&engine).and_then(|e| e.get("metrics")).and_then(Node::as_map) {
            metrics.extend(listed.keys().cloned());
        }
    }
    let promised: BTreeSet<String> = m
        .node
        .get("promises")
        .and_then(Node::as_map)
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default();
    let mut names: Vec<&String> = conditions.keys().collect();
    names.sort();
    for name in names {
        let Some(c) = conditions.get(name.as_str()).map(|e| &e.node) else {
            continue;
        };
        let at = span(&format!("revision.holds-if.{name}"));
        if !metrics.contains(name) && !promise_words.contains(name) && !measured.contains(name) {
            let mut known: Vec<String> = metrics.iter().cloned().collect();
            known.sort();
            diags.push(Diagnostic::error(
                UNKNOWN,
                at.clone(),
                format!(
                    "`holds-if` of '{}' reads '{name}', which no engine of its pools lists as a metric and which is no promise or measured value: it would never be known, and an unknown value never passes.",
                    m.name
                ),
                if known.is_empty() {
                    "Hold the change to a promise word (`first-reply-within`, …) or a measured value (`error-rate`, …).".to_string()
                } else {
                    format!("Name a metric the engines list ({}), a promise word or a measured value.", known.join(", "))
                },
            ));
        }
        let kept = c.get("kept").is_some_and(|k| matches!(k.value, Value::Bool(true)) || text_of(k).as_deref() == Some("yes"));
        if kept && !promised.contains(name) {
            diags.push(Diagnostic::error(
                UNKNOWN,
                at.clone(),
                format!("`holds-if.{name}` says `kept: yes`, and '{}' promises no `{name}` to keep.", m.name),
                format!("Promise `{name}` under `promises:`, or hold the value to `less-than` or `more-than`."),
            ));
        }
        for side in ["less-than", "more-than"] {
            if let Some(v) = c.get(side).and_then(text_of)
                && !threshold_reads(&v)
            {
                diags.push(Diagnostic::error(
                    UNREAD,
                    span(&format!("revision.holds-if.{name}.{side}")),
                    format!("`{side}: {v}` of `holds-if.{name}` reads as no number, share or length of time."),
                    "Write a number (`0.5`), a share (`1%`) or a length of time (`500ms`).".to_string(),
                ));
            }
        }
        let statistic = c.get("statistic").and_then(text_of);
        let has_at = c.get("at").is_some();
        match (statistic.as_deref(), has_at) {
            (Some("percentile"), false) => diags.push(Diagnostic::error(
                UNREAD,
                at.clone(),
                format!("`holds-if.{name}` reads a percentile and says not which."),
                "Add `at: p95` (or `p50`, `p99`).".to_string(),
            )),
            (Some(s), true) if s != "percentile" => diags.push(Diagnostic::error(
                UNREAD,
                span(&format!("revision.holds-if.{name}.at")),
                format!("`holds-if.{name}` reads a {s} and names a percentile with `at:`, which only a percentile has."),
                "Remove `at:`, or read `statistic: percentile`.".to_string(),
            )),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restore_and_a_threshold_read_as_written() {
        let hex = "0123456789abcdef".repeat(4);
        assert!(restores_reads(&format!("3f2a9c1b7d4e@sha256:{hex}")));
        assert!(!restores_reads("3f2a9c1b7d4e"));
        assert!(!restores_reads(&format!("3f2a9c1b7d4e@sha256:{}", hex.to_uppercase())));
        assert!(!restores_reads(&format!("@sha256:{hex}")));
        assert!(threshold_reads("1%") && threshold_reads("0.5") && threshold_reads("500ms"));
        assert!(!threshold_reads("low"));
    }
}
