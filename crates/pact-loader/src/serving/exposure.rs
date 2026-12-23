//! **exposure** — how a model is reached, priced and measured (docs/101
//! §4.11c, j, l, m; §5.2): `served-by.called-as` and `serves`, a deployment's
//! `callers:`, the figures a device class publishes, the promises phase 3
//! adds, the planner's predictions, the prefix reuse a measurement claims,
//! and a load outside the envelope a revision was planned for.
//!
//! Owner: slice S4 (phases 3-4); the statistics a figure and a promise are
//! held at ([`quantile`], [`Coverage`], the lower-percentile rule): slice S9
//! (phases 5-6, D12).
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-row-that-serves-what-its-deployment-does-not` | a row's `served-by` line names a deployment and `serves:` a kind of call that deployment's `route.api` is not |
//! | `serving/more-than-five-fallbacks` | a class of caller `falls-back-to` more than five models |
//! | `serving/a-fallback-to-its-own-model` | a class of caller falls back to a model the deployment itself serves |
//! | `serving/a-retry-after-the-first-word` | a class of caller retries `after-first-word: yes` on a deployment whose answer the caller hears streamed |
//! | `serving/a-device-figure-that-does-not-read` | a device class's `compute` keyed by a number format the class does not list under `facts.number-formats`, or a `compute`, `memory-bandwidth` or `power` figure that does not read as an operations rate, a byte rate or watts |
//! | `loader/a-price-that-does-not-read` | a device class's `price` keyed by no kind of capacity (`device-request.quota`'s words), or a price or `bought-for` that is not an amount of money (money per hour for a price) |
//! | `serving/a-device-figure-with-no-source` | a device class's figure that is not `unknown` and says nowhere where it came from (`provenance:`) |
//! | `serving/a-mean-promised-as-worst-case` | `promises.statistic: mean` without `measured-at: typical` (doc 101 test 27) |
//! | `serving/a-promise-this-work-cannot-be-measured-by` | `promises.tokens-per-second-at-least` where no work the caller hears streams tokens, as `per-word-under` is held in `load` |
//! | `serving/a-promise-that-does-not-read` | `promises.power-at-most` that is not watts |
//! | `serving/a-prediction-that-does-not-read` | a `revision.predicted` key outside `first-reply-within`, `per-word-under`, `tokens-per-second`, `starts-within`; a `low` or `high` that does not read as the key's kind of figure; `low` above `high` |
//! | `serving/a-prefix-reuse-the-deployment-does-not-bear-out` | a `measurements/` record claims `prefix-reuse: guaranteed` and the measured deployment is not built for it ([`prefix_reuse`]; doc 101 test 14). `opportunistic` is what was seen, not a promise about how the deployment is built — an engine may reuse a start on its own — so it is not held to the build |
//! | `serving/a-published-figure-with-no-measurement` | a `measurements/` record publishes only figures phase 3 adds (`throughput`, `queued-for`, `error-rate`, `cache-hit-rate`, `acceptance-rate`, `served-window`) and does not name its `harness` and `sample-size`; one that publishes the older figures is `rows`' to refuse |
//! | `serving/a-figure-at-a-lower-quantile-than-promised` (warning) | a row's figures hold at a stated statistic (its `speed.statistic`, else the `statistic` of the measurement of a deployment that serves it) below a quantile promised over it: the serving deployment's `promises.statistic`, or [`PROMISED_WHEN_UNSAID`] for an agent a binding binds to the row (a binding records no `measured-at:`) — phase 6, D12 |
//! | `serving/a-load-outside-the-envelope` (note) | `revision.planned-for` is written and the measurement was driven at more requests at once, or `expects:` arrives faster, holds more at once, or sends larger requests than it says — reported, never refused |
//!
//! # Why each one is Rust
//!
//! Each compares two lines, usually of two files: a row with its
//! deployment's route, a fallback with the models the pools load, a retry
//! with what the engines' records say streams, a figure's key with the
//! words its class lists, a measurement with the deployment it measures.
//! None of it names an engine: what streams and which cache an engine keeps
//! are read from its record, through the resolved deployment's tokens.
//!
//! [`prefix_reuse`] is here rather than in `pact-control`, so the check that
//! a measurement does not claim more than the deployment bears out and the
//! publisher that prints it read one function.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;
use pact_schema::Ty;

use super::capability::{Key, Lookup, lookup_under};
use super::resolved::ResolvedDeployment;
use super::route::{Graph, pools_running};
use super::{Basis, Catalogue, Merged, at, decide_on, quantities, span_of, text_of, words};

pub const SERVES: &str = "serving/a-row-that-serves-what-its-deployment-does-not";
pub const TOO_MANY_FALLBACKS: &str = "serving/more-than-five-fallbacks";
pub const OWN_FALLBACK: &str = "serving/a-fallback-to-its-own-model";
pub const RETRY: &str = "serving/a-retry-after-the-first-word";
pub const DEVICE_FIGURE: &str = "serving/a-device-figure-that-does-not-read";
pub const PRICE: &str = "loader/a-price-that-does-not-read";
pub const NO_SOURCE: &str = "serving/a-device-figure-with-no-source";
pub const MEAN: &str = "serving/a-mean-promised-as-worst-case";
pub const UNMEASURABLE: &str = "serving/a-promise-this-work-cannot-be-measured-by";
pub const PROMISE: &str = "serving/a-promise-that-does-not-read";
pub const PREDICTION: &str = "serving/a-prediction-that-does-not-read";
pub const REUSE: &str = "serving/a-prefix-reuse-the-deployment-does-not-bear-out";
pub const ENVELOPE: &str = "serving/a-load-outside-the-envelope";
pub const UNMEASURED: &str = "serving/a-published-figure-with-no-measurement";
/// Phase 6 (D12): figures held at a lower share of requests than promised.
pub const LOWER_QUANTILE: &str = "serving/a-figure-at-a-lower-quantile-than-promised";

/// The figures of a measurement phase 3 adds; the older ones are
/// `rows`' (`input-seconds`, `output-per-second`, `per-class`,
/// `prefix-reuse`).
const PHASE_THREE_FIGURES: &[&str] = &["throughput", "queued-for", "error-rate", "cache-hit-rate", "acceptance-rate", "served-window"];
const OLDER_FIGURES: &[&str] = &["input-seconds", "output-per-second", "per-class"];

/// The most models one class of caller may fall back to (docs/101 §4.11j).
pub const FALLBACKS_AT_MOST: usize = 5;

/// What `revision.predicted` may predict (docs/101 §4.11m), each with the
/// kind of figure its `low` and `high` are: a length of time, or a rate.
pub const PREDICTED: &[(&str, Figure)] = &[
    ("first-reply-within", Figure::Duration),
    ("per-word-under", Figure::Duration),
    ("tokens-per-second", Figure::Number),
    ("starts-within", Figure::Duration),
];

/// The kind of figure a prediction is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    Duration,
    Number,
}

/// The words `measurement.prefix-reuse` takes, from the least to the most
/// reuse a deployment can promise.
pub const REUSE_WORDS: [&str; 3] = ["none", "opportunistic", "guaranteed"];

/// What `found-by:` says when a kept entry is found by the start of the
/// request that wants it: a session's own last turn (`session-prefix`), or
/// any earlier request that began the same way (`prefix`), which includes
/// the session's own.
pub const FOUND_BY_START: [&str; 2] = ["session-prefix", "prefix"];

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    serves(cat, merged, diags);
    for m in merged {
        callers(cat, m, diags);
        promises(cat, &m.node, diags);
        predictions(&m.node, diags);
        if !m.is_fixture {
            envelope(cat, m, diags);
        }
    }
    devices(cat, diags);
    measured_reuse(cat, merged, diags);
    unmeasured(cat, diags);
    lower_quantiles(cat, merged, diags);
}

/// `serving/a-published-figure-with-no-measurement`, for a record whose
/// figures are only those phase 3 adds.
fn unmeasured(cat: &Catalogue, diags: &mut Diagnostics) {
    for (deployment, entry) in cat.measurements().into_iter().flatten() {
        let record = &entry.node;
        let older = OLDER_FIGURES.iter().any(|f| record.get(f).is_some())
            || record.get("prefix-reuse").and_then(text_of).is_some_and(|w| w != "none");
        let new: Vec<String> = PHASE_THREE_FIGURES
            .iter()
            .filter(|f| record.get(f).is_some())
            .map(|f| (*f).to_string())
            .collect();
        if older || new.is_empty() {
            continue;
        }
        let Some(provenance) = record.get("provenance") else {
            continue; // `required:`, the schema's refusal
        };
        let missing: Vec<String> = ["harness", "sample-size"]
            .into_iter()
            // A blank harness names no harness.
            .filter(|f| provenance.get(f).and_then(text_of).is_none_or(|t| t.trim().is_empty()))
            .map(|f| format!("'{f}'"))
            .collect();
        if missing.is_empty() {
            continue;
        }
        diags.push(Diagnostic::error(
            UNMEASURED,
            span_of(record, "provenance").unwrap_or_else(|| record.span.clone()),
            format!(
                "`measurements/{deployment}.yaml` publishes {}, and its provenance has no {}. A \
                 figure that does not say how it was measured cannot be told from a prediction.",
                listed(&new),
                missing.join(" or ")
            ),
            "Say how it was measured under `provenance:` — `harness:` and `sample-size:` — or \
             take out each figure nobody has measured: a figure left out is unknown."
                .to_string(),
        ));
    }
}

// ─────────────────────────────────────────────────────────── readings

/// A non-negative number with an optional fraction, as an amount is
/// written.
fn number(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `<number> <unit>` or `<number><unit>`: the number, and the unit as
/// written.
fn split_unit(text: &str) -> Option<(f64, String)> {
    let t = text.trim();
    let at = t.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (n, unit) = t.split_at(at);
    Some((number(n)?, unit.trim().to_string()))
}

/// An amount of money, `0.05 USD` (the schema's money reader), at or above
/// nothing: `(amount, currency)`.
pub fn money(text: &str) -> Option<(f64, String)> {
    let node = Node::str(text.trim(), Span::whole_file("an amount of money"));
    match pact_schema::coerce::check(&node, &Ty::Money) {
        Some(pact_schema::coerce::Coerced::Money { amount, currency }) if amount >= 0.0 && amount.is_finite() => {
            Some((amount, currency))
        }
        _ => None,
    }
}

/// Money per hour, as a device class's `price` is written: an amount of
/// money (the field is per hour), optionally followed by `per hour`,
/// `an hour`, `/h` or `/hour`.
pub fn money_per_hour(text: &str) -> Option<(f64, String)> {
    let t = text.trim();
    let bare = ["per hour", "an hour", "/hour", "/h"]
        .iter()
        .find_map(|s| t.strip_suffix(s))
        .unwrap_or(t);
    money(bare)
}

/// Watts: `700 W`, `0.7 kW`.
pub fn watts(text: &str) -> Option<f64> {
    let (n, unit) = split_unit(text)?;
    match unit.as_str() {
        "W" => Some(n),
        "kW" => Some(n * 1e3),
        _ => None,
    }
}

/// Bytes a second: `3.35 TB/s`, `900 GiB/s`.
pub fn bytes_per_second(text: &str) -> Option<f64> {
    let (n, unit) = split_unit(text)?;
    let unit = unit.strip_suffix("/s")?;
    let scale = match unit {
        "B" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024f64,
        "MiB" => 1024f64.powi(2),
        "GiB" => 1024f64.powi(3),
        "TiB" => 1024f64.powi(4),
        _ => return None,
    };
    Some(n * scale)
}

/// Operations a second: `1979 TFLOP/s`, `400 TOP/s`.
pub fn operations_per_second(text: &str) -> Option<f64> {
    let (n, unit) = split_unit(text)?;
    let unit = unit.strip_suffix("/s")?;
    let prefix = unit.strip_suffix("FLOP").or_else(|| unit.strip_suffix("OP"))?;
    let scale = match prefix {
        "" => 1.0,
        "K" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        "E" => 1e18,
        _ => return None,
    };
    Some(n * scale)
}

/// A length of time, in seconds, by the schema's duration reader.
pub fn seconds(text: &str) -> Option<f64> {
    let node = Node::str(text.trim(), Span::whole_file("a length of time"));
    match pact_schema::coerce::check(&node, &Ty::Duration) {
        Some(pact_schema::coerce::Coerced::Duration(ms)) => Some(ms as f64 / 1000.0),
        _ => None,
    }
}

/// The closed words of `<group>.<field>`, in the schema's order.
fn choices(cat: &Catalogue, group: &str, field: &str) -> Vec<String> {
    fn of(ty: &Ty) -> Vec<String> {
        match ty {
            Ty::OneOf(words) => words.clone(),
            Ty::ListOf(inner) => of(inner),
            _ => Vec::new(),
        }
    }
    cat.schema
        .group(group)
        .and_then(|g| g.fields.iter().find(|f| f.name == field))
        .map(|f| of(&f.ty))
        .unwrap_or_default()
}

fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => quoted.concat(),
    }
}

// ─────────────────────────────────────────────────────────── statistics

/// The statistic an agent's latency promise is held at when its `limits:`
/// write no `measured-at:` — the reading the run report has always made
/// (the Python port's `Slo.measured_at` defaults to it) and the one a
/// binding is read at, since a binding records no `measured-at:` (D12).
pub const PROMISED_WHEN_UNSAID: &str = "p95";

/// The share of requests a statistic word names, as a percentile: `p95` →
/// 95. `None` for a word that is no percentile (`mean`, `max`).
pub fn quantile(word: &str) -> Option<u32> {
    let n: u32 = word.trim().strip_prefix('p')?.parse().ok()?;
    (1..=99).contains(&n).then_some(n)
}

/// Whether a figure held at one statistic keeps a promise held at another
/// (D12; docs/101 §10 price 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// The figure holds for at least the share of requests promised: `p99`
    /// for a `p95` promise, or `p95` for one.
    Covers,
    /// The figure holds for fewer requests than promised: `p50` for `p95`.
    Below,
    /// The figure says for which share of requests it holds nowhere.
    Unstated,
    /// The promise is held at no percentile (`mean`, `max`): no percentile
    /// figure can keep it.
    NotAPercentile,
}

impl Coverage {
    /// Whether a figure held at `measured` keeps a promise held at
    /// `promised`. Only a percentile at or above the promise's does.
    pub fn of(measured: Option<&str>, promised: &str) -> Coverage {
        let Some(wanted) = quantile(promised) else {
            return Coverage::NotAPercentile;
        };
        match measured.map(str::trim).filter(|m| !m.is_empty()) {
            None => Coverage::Unstated,
            Some(m) => match quantile(m) {
                Some(have) if have >= wanted => Coverage::Covers,
                _ => Coverage::Below,
            },
        }
    }

    pub fn covers(self) -> bool {
        self == Coverage::Covers
    }

    /// One sentence: which statistic was measured, which promised, and
    /// whether the one keeps the other.
    pub fn says(self, measured: Option<&str>, promised: &str) -> String {
        match (self, measured) {
            (Coverage::Covers, Some(m)) => format!("measured at {m}, promised at {promised}: the figure holds for at least the share promised"),
            (Coverage::Below, Some(m)) => format!(
                "measured at {m}, promised at {promised}: a figure that holds for fewer requests than \
                 promised says nothing of the slowest ones the promise covers"
            ),
            (Coverage::NotAPercentile, m) => format!(
                "measured at {}, promised at {promised}: no percentile figure keeps a promise over \
                 the {}",
                m.unwrap_or("no stated statistic"),
                if promised.trim() == "mean" { "mean, which is the typical value and never the worst case" } else { "worst case" }
            ),
            _ => format!(
                "promised at {promised}, and the measurement says nowhere which share of requests its \
                 figures hold for (`statistic:`)"
            ),
        }
    }
}

/// `serving/a-figure-at-a-lower-quantile-than-promised`: a row whose
/// figures are said to hold at a lower percentile than a promise made over
/// it. The statistic stated is the row's `speed.statistic`, else the
/// `statistic:` of the measurement of the deployment the line names; the
/// promises are that deployment's own `promises.statistic` (when it promises
/// a length of time) and, for every agent a binding binds to the row,
/// [`PROMISED_WHEN_UNSAID`]: a binding records no `measured-at:`, so a bound
/// agent's promise is read at the statistic an agent's limits are read at
/// when they say none. A warning: the agent's own `measured-at:` is the
/// workspace's to say, and a catalogue check cannot see it. A figure at no
/// stated statistic and a promise over the mean are not warned of here
/// (nothing is stated to compare; `a-mean-promised-as-worst-case` holds the
/// mean) — `figures::bind` makes either provisional.
fn lower_quantiles(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let records = super::bindings::bindings(cat);
    for (model, entry) in cat.models().into_iter().flatten() {
        let row = &entry.node;
        let row_stated = at(row, "speed.statistic").and_then(text_of);
        let mut agents: Vec<String> = records
            .iter()
            .flat_map(|r| r.binds.iter().filter(|b| b.model == *model).map(move |b| format!("{}/{}", r.workspace, b.agent)))
            .collect();
        agents.sort();
        agents.dedup();
        for deployment in super::bindings::deployments_of(row) {
            let measurement = cat.measurement(&deployment);
            let (stated, said_by, span) = match &row_stated {
                Some(w) => (
                    w.clone(),
                    format!("the row '{model}' says (`speed.statistic`)"),
                    span_of(row, "speed.statistic").unwrap_or_else(|| entry.key_span.clone()),
                ),
                None => match measurement.and_then(|m| m.get("statistic")).and_then(text_of) {
                    Some(w) => (
                        w,
                        format!("`measurements/{deployment}.yaml` says"),
                        measurement.and_then(|m| span_of(m, "statistic")).unwrap_or_else(|| entry.key_span.clone()),
                    ),
                    None => continue,
                },
            };
            let mut short: Vec<String> = Vec::new();
            let promises = merged
                .iter()
                .find(|m| !m.is_fixture && m.name == deployment)
                .and_then(|m| m.node.get("promises"));
            let promises_time = promises.is_some_and(|p| ["first-reply-within", "per-word-under", "finishes-within"].iter().any(|w| p.get(w).is_some()));
            if let Some(p) = promises.and_then(|p| p.get("statistic")).and_then(text_of)
                && promises_time
                && quantile(&p).is_some()
                && Coverage::of(Some(&stated), &p) == Coverage::Below
            {
                short.push(format!("'{deployment}' promises its lengths of time at {p}"));
            }
            if !agents.is_empty() && Coverage::of(Some(&stated), PROMISED_WHEN_UNSAID) == Coverage::Below {
                short.push(format!(
                    "{} {} bound to it, and a bound agent's promise is read at {PROMISED_WHEN_UNSAID} \
                     (a binding records no `measured-at:`)",
                    listed(&agents),
                    if agents.len() == 1 { "is" } else { "are" }
                ));
            }
            if short.is_empty() {
                continue;
            }
            diags.push(Diagnostic::warning(
                LOWER_QUANTILE,
                span,
                format!(
                    "{said_by} the figures '{model}' is served at by '{deployment}' hold at {stated}, and {}. \
                     A figure at {stated} says nothing of the slower requests a promise at a higher \
                     percentile covers, so it never keeps that promise.",
                    short.join("; and ")
                ),
                format!(
                    "Measure '{deployment}' at the percentile promised — `statistic:` in \
                     `measurements/{deployment}.yaml` — or promise no more than {stated}."
                ),
            ));
        }
    }
}

// ─────────────────────────────────────────────────────────── prefix reuse

/// How far requests that share a start reuse it, as `rd` is built (docs/101
/// §5.2), and why: one of [`REUSE_WORDS`].
///
/// - `guaranteed`: a kept store of state an engine of the deployment keeps
///   (a `keeps:` token of a pool's engine) is found by the request's start
///   ([`FOUND_BY_START`]), a scorer of the route `keeps:` that store (the
///   affinity is read from the chooser, never from a scorer's name), and the
///   store forgets an entry no sooner than the p95 gap between turns
///   (`expects.turns.gap`, by [`super::demand::cache_holds`]). Only within one
///   `kept-apart-by` partition, which `why` says.
/// - `opportunistic`: such a store, and any of the three missing.
/// - `none`: no store of an engine's kept state.
pub fn prefix_reuse(rd: &ResolvedDeployment) -> (&'static str, String) {
    let kept_by_engines: BTreeSet<&str> = rd
        .pools
        .iter()
        .filter(|p| !p.outside)
        .flat_map(|p| p.engine.tokens.iter())
        .filter(|t| t.section == "keeps")
        .map(|t| t.name.as_str())
        .collect();
    let caches: Vec<_> = rd
        .keeps
        .iter()
        .filter(|k| k.kind.as_deref().is_some_and(|kind| kept_by_engines.contains(kind)))
        .collect();
    if caches.is_empty() {
        return (
            REUSE_WORDS[0],
            format!(
                "'{}' keeps none of its engines' state between requests, so every request reads \
                 its whole input",
                rd.deployment
            ),
        );
    }
    let gap = rd
        .field("expects.turns.gap")
        .and_then(|f| f.value.as_str().map(str::to_string))
        .and_then(|g| seconds(&g).map(|s| (g, s)));
    let mut best: Option<(&'static str, String)> = None;
    for k in caches {
        let found = k.found_by.as_deref().map(str::trim);
        let by_start = found.is_some_and(|f| FOUND_BY_START.contains(&f));
        let chooser = rd.route.choosers.iter().find(|c| c.keeps.as_deref() == Some(k.name.as_str()));
        let after = k.forgets_after.as_deref().and_then(|a| seconds(a).map(|s| (a.to_string(), s)));
        let holds = match (&after, &gap) {
            (Some((_, a)), Some((_, g))) => Some(super::demand::cache_holds(*a, *g)),
            _ => None,
        };
        let kind = k.kind.clone().unwrap_or_default();
        let mut missing: Vec<String> = Vec::new();
        if !by_start {
            missing.push(match found {
                Some(f) => format!("it is found by '{f}', not by the request's start"),
                None => "it does not say it is found by the request's start (`found-by:`)".to_string(),
            });
        }
        if chooser.is_none() {
            missing.push(format!(
                "no scorer of the route chooses a member by it (`chooses-by: [{{scorer: …, keeps: {}}}]`), \
                 so a request lands where its start is kept only by chance",
                k.name
            ));
        }
        match (holds, &after, &gap) {
            (Some(true), _, _) => {}
            (Some(false), Some((a, _)), Some((g, _))) => missing.push(format!(
                "it forgets an entry after {a}, sooner than the p95 gap between turns ({g})"
            )),
            (_, None, _) => missing.push("it does not say when it forgets an entry (`forgets.after`)".to_string()),
            _ => missing.push("the load does not say the gap between turns (`expects.turns.gap`)".to_string()),
        }
        let partition = k.kept_apart_by.clone().unwrap_or_else(|| "tenant".to_string());
        let within = if partition == "nothing" {
            "shared across every caller (`kept-apart-by: nothing`)".to_string()
        } else {
            format!(
                "only within one {partition} (`kept-apart-by: {partition}`): requests of two {partition}s never share a start"
            )
        };
        let this = if missing.is_empty() {
            let (a, _) = after.clone().unwrap_or_default();
            let (g, _) = gap.clone().unwrap_or_default();
            (
                REUSE_WORDS[2],
                format!(
                    "'{}' keeps the engine's '{kind}' found by the request's start, the scorer '{}' \
                     chooses the member that holds it, and it forgets an entry after {a}, no sooner \
                     than the p95 gap between turns ({g}); {within}",
                    k.name,
                    chooser.map(|c| c.scorer.as_str()).unwrap_or_default(),
                ),
            )
        } else {
            (
                REUSE_WORDS[1],
                format!("'{}' keeps the engine's '{kind}', and {}; {within}", k.name, missing.join("; ")),
            )
        };
        let rank = |w: &str| REUSE_WORDS.iter().position(|x| *x == w).unwrap_or(0);
        if best.as_ref().is_none_or(|(w, _)| rank(this.0) > rank(w)) {
            best = Some(this);
        }
    }
    best.unwrap_or((REUSE_WORDS[0], String::new()))
}

/// `serving/a-prefix-reuse-the-deployment-does-not-bear-out`: a measurement
/// claims more reuse than the deployment it measures is built for.
fn measured_reuse(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let rank = |w: &str| REUSE_WORDS.iter().position(|x| *x == w);
    for (deployment, entry) in cat.measurements().into_iter().flatten() {
        let Some(claimed) = entry.node.get("prefix-reuse").and_then(text_of) else {
            continue;
        };
        let Some(claimed_rank) = rank(&claimed) else {
            continue; // the schema's refusal
        };
        // Only a guarantee is a claim about how the deployment is built;
        // `opportunistic` reuse is what a run saw, and an engine may reuse a
        // start on its own, with nothing in the deployment to say so.
        if claimed_rank < REUSE_WORDS.len() - 1 {
            continue;
        }
        let Some(m) = merged.iter().find(|m| !m.is_fixture && &m.name == deployment) else {
            continue;
        };
        let Ok(rd) = super::resolved::resolve(cat, m, None) else {
            continue; // the resolver has said why
        };
        let (built, why) = prefix_reuse(&rd);
        if rank(built).is_some_and(|b| b >= claimed_rank) {
            continue;
        }
        diags.push(Diagnostic::error(
            REUSE,
            span_of(&entry.node, "prefix-reuse").unwrap_or_else(|| entry.node.span.clone()),
            format!(
                "`measurements/{deployment}.yaml` says requests sharing a start were measured \
                 reusing it '{claimed}', and '{deployment}' is built for '{built}': {why}. Reuse \
                 is read off the deployment, never taken from a measurement's word for it."
            ),
            format!(
                "Write `prefix-reuse: {built}`, or build '{deployment}' for '{claimed}' reuse — a \
                 kept cache found by the request's start, a scorer that `keeps:` it, and \
                 `forgets.after` no sooner than `expects.turns.gap`."
            ),
        ));
    }
}

// ─────────────────────────────────────────────────────────── served-by.serves

/// `serving/a-row-that-serves-what-its-deployment-does-not`. A deployment
/// whose route writes no `api:` says nothing a line can be held to.
fn serves(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for (model, entry) in cat.models().into_iter().flatten() {
        for line in entry.node.get("served-by").and_then(Node::as_list).into_iter().flatten() {
            let Some(named) = line.get("deployment").and_then(text_of) else {
                continue;
            };
            let said = words(line.get("serves"));
            if said.is_empty() {
                continue;
            }
            let Some(m) = merged.iter().find(|m| !m.is_fixture && m.name == named) else {
                continue;
            };
            let Some(api) = at(&m.node, "route.api").and_then(text_of) else {
                continue;
            };
            let beyond: Vec<String> = said.iter().filter(|s| **s != api).cloned().collect();
            if beyond.is_empty() {
                continue;
            }
            let mut d = Diagnostic::error(
                SERVES,
                span_of(line, "serves").unwrap_or_else(|| line.span.clone()),
                format!(
                    "This way of serving '{model}' says it answers {} calls, and its deployment \
                     '{named}' answers '{api}' calls (`route.api: {api}`), so a caller sent here \
                     for {} would be turned away.",
                    listed(&said),
                    listed(&beyond)
                ),
                format!("Write `serves: [{api}]`, or name a deployment whose route answers {}.", listed(&beyond)),
            );
            if let Some(span) = span_of(&m.node, "route.api") {
                d = d.with_related(span, "what the deployment answers");
            }
            diags.push(d);
        }
    }
}

// ─────────────────────────────────────────────────────────── callers

/// The models a deployment's own pools load.
fn own_models(node: &Node) -> BTreeSet<String> {
    node.get("pools")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter(|(_, p)| p.node.get("outside").and_then(text_of).as_deref() != Some("yes"))
        .flat_map(|(_, p)| words(p.node.get("models")))
        .collect()
}

/// `serving/more-than-five-fallbacks`, `serving/a-fallback-to-its-own-model`
/// and `serving/a-retry-after-the-first-word`.
fn callers(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let node = &m.node;
    let Some(classes) = node.get("callers").and_then(Node::as_map) else {
        return;
    };
    let own = own_models(node);
    let mut streamed: Option<Option<Vec<(String, String)>>> = None;
    for (class, entry) in classes {
        let base = format!("callers.{class}");
        let fallbacks = words(entry.node.get("falls-back-to"));
        let at_list = span_of(node, &format!("{base}.falls-back-to")).unwrap_or_else(|| entry.key_span.clone());
        if fallbacks.len() > FALLBACKS_AT_MOST {
            diags.push(Diagnostic::error(
                TOO_MANY_FALLBACKS,
                at_list.clone(),
                format!(
                    "Callers of the class '{class}' fall back to {} models, and a class falls \
                     back to at most {FALLBACKS_AT_MOST}: each one is another model every \
                     workspace bound here must pass its evals on.",
                    fallbacks.len()
                ),
                format!("Keep the first {FALLBACKS_AT_MOST} under `falls-back-to:` and take the rest out."),
            ));
        }
        let to_self: Vec<String> = fallbacks.iter().filter(|f| own.contains(*f)).cloned().collect();
        if !to_self.is_empty() {
            diags.push(Diagnostic::error(
                OWN_FALLBACK,
                at_list,
                format!(
                    "Callers of the class '{class}' fall back to {}, which this deployment serves \
                     itself: when it cannot answer, the same pools would be asked again.",
                    listed(&to_self)
                ),
                format!("Take {} out of `falls-back-to:`, and name another model.", listed(&to_self)),
            ));
        }
        let retries_after = at(&entry.node, "retries.after-first-word").and_then(text_of);
        if retries_after.as_deref() != Some("yes") {
            continue;
        }
        let heard = streamed.get_or_insert_with(|| heard_streams(cat, node)).clone();
        let Some(heard) = heard else {
            continue; // nothing can be said of what streams
        };
        let streaming: Vec<String> = heard
            .iter()
            .filter(|(_, s)| s != "nothing")
            .map(|(w, s)| format!("'{w}' streams {s}"))
            .collect();
        if streaming.is_empty() {
            continue;
        }
        diags.push(Diagnostic::error(
            RETRY,
            span_of(node, &format!("{base}.retries.after-first-word")).unwrap_or_else(|| entry.key_span.clone()),
            format!(
                "Callers of the class '{class}' are retried after the first word of the answer, \
                 and the answer is streamed ({}): a retry would tell the caller the start twice.",
                streaming.join(", ")
            ),
            "Take `after-first-word: yes` out: a streamed call is retried only before its first \
             word."
                .to_string(),
        ));
    }
}

/// What the caller hears of each work the route reaches, `(work, streams)`
/// sorted: its engine token's `streams:` (`nothing` when unsaid), unless
/// every step out of it sends back only its final result or nothing and it
/// is not the work that answers. `None` when the route reaches nothing that
/// can be said, or a reached work's engine token cannot be found.
fn heard_streams(cat: &Catalogue, node: &Node) -> Option<Vec<(String, String)>> {
    Some(heard_with_basis(cat, node)?.into_iter().map(|(w, s, _)| (w, s)).collect())
}

fn heard_with_basis(cat: &Catalogue, node: &Node) -> Option<Vec<(String, String, Basis)>> {
    let graph = Graph::of(node)?;
    let reached = graph.reachable()?;
    let answers_from = graph.route.get("answers-from").and_then(text_of);
    let mut out = Vec::new();
    for work in &reached {
        let kind = at(node, &format!("work.{work}.kind")).and_then(text_of)?;
        for pool in pools_running(node, work) {
            let pool = at(node, &format!("pools.{pool}"))?;
            let Lookup::Listed(token) = lookup_under(cat, &Key::of_pool(pool), "work-kinds", &kind) else {
                return None;
            };
            let streams = token.node.get("streams").and_then(text_of).unwrap_or_else(|| "nothing".into());
            let returns: Vec<String> = graph.out_of(work).filter_map(|s| s.returns()).collect();
            let out_count = graph.out_of(work).count();
            let quiet = returns.iter().filter(|r| matches!(r.as_str(), "final" | "none")).count();
            let heard = if returns.iter().any(|r| r == "stream") || answers_from.as_deref() == Some(work.as_str()) {
                streams
            } else if out_count > 0 && quiet == out_count {
                "nothing".to_string()
            } else {
                streams
            };
            out.push((work.clone(), heard, token.basis));
        }
    }
    out.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    Some(out)
}

// ─────────────────────────────────────────────────────────── promises

/// `serving/a-mean-promised-as-worst-case`, `tokens-per-second-at-least` on
/// work that streams no tokens, and `power-at-most` that is not watts.
fn promises(cat: &Catalogue, node: &Node, diags: &mut Diagnostics) {
    let Some(promises) = node.get("promises") else {
        return;
    };
    if promises.get("statistic").and_then(text_of).as_deref() == Some("mean") {
        let measured_at = promises.get("measured-at").and_then(text_of);
        if measured_at.as_deref() != Some("typical") {
            let said = match &measured_at {
                Some(w) => format!("is said to be measured at '{w}'"),
                None => "does not say it is measured at the typical load (`measured-at:`)".to_string(),
            };
            diags.push(Diagnostic::error(
                MEAN,
                span_of(node, "promises.statistic").unwrap_or_else(|| promises.span.clone()),
                format!(
                    "These promises are written over the mean, and {said}. A mean is the typical \
                     value: half the requests take longer, so it can never back a promise a caller \
                     reads as \"always\"."
                ),
                "Write `measured-at: typical` beside `statistic: mean`, or promise a percentile — \
                 `statistic: p95` — for the worst case."
                    .to_string(),
            ));
        }
    }
    if let Some(written) = promises.get("power-at-most").and_then(text_of)
        && watts(&written).is_none()
    {
        diags.push(Diagnostic::error(
            PROMISE,
            span_of(node, "promises.power-at-most").unwrap_or_else(|| promises.span.clone()),
            format!("`power-at-most: {written}` does not read as power: a number of watts."),
            "Write the most the deployment may draw in watts — `12000 W` or `12 kW`.".to_string(),
        ));
    }
    if promises.get("tokens-per-second-at-least").is_some() {
        let Some(heard) = heard_with_basis(cat, node) else {
            return;
        };
        if heard.is_empty() || heard.iter().any(|(_, s, _)| s == "tokens") {
            return;
        }
        let basis = if heard.iter().all(|(_, _, b)| *b == Basis::Baseline) { Basis::Baseline } else { Basis::Exact };
        let said: Vec<String> = heard.iter().map(|(w, s, _)| format!("'{w}' streams {s}")).collect();
        diags.push(decide_on(
            basis,
            Diagnostic::error(
                UNMEASURABLE,
                span_of(node, "promises.tokens-per-second-at-least").unwrap_or_else(|| promises.span.clone()),
                format!(
                    "`tokens-per-second-at-least` is how fast tokens stream, and no work the \
                     caller hears streams tokens ({}), so there is no rate to measure.",
                    said.join(", ")
                ),
                "Take `tokens-per-second-at-least` out, and promise `finishes-within` or a \
                 `rate-at-least` instead."
                    .to_string(),
            ),
        ));
    }
}

// ─────────────────────────────────────────────────────────── predictions

/// `serving/a-prediction-that-does-not-read`.
fn predictions(node: &Node, diags: &mut Diagnostics) {
    let Some(predicted) = at(node, "revision.predicted").and_then(Node::as_map) else {
        return;
    };
    let names: Vec<String> = PREDICTED.iter().map(|(n, _)| (*n).to_string()).collect();
    for (key, entry) in predicted {
        let Some((_, kind)) = PREDICTED.iter().find(|(n, _)| n == key) else {
            diags.push(Diagnostic::error(
                PREDICTION,
                entry.key_span.clone(),
                format!("'{key}' is not something a revision's figures are predicted for."),
                format!("Predict one of {}.", listed(&names)),
            ));
            continue;
        };
        let read = |field: &str| -> Option<Result<f64, String>> {
            let written = entry.node.get(field).and_then(text_of)?;
            let value = match kind {
                Figure::Duration => seconds(&written),
                Figure::Number => number(&written),
            };
            Some(value.ok_or(written))
        };
        let mut both = Vec::new();
        for field in ["low", "high"] {
            match read(field) {
                Some(Ok(v)) => both.push(v),
                Some(Err(written)) => diags.push(Diagnostic::error(
                    PREDICTION,
                    span_of(&entry.node, field).unwrap_or_else(|| entry.key_span.clone()),
                    format!(
                        "The predicted {field} of '{key}' is `{written}`, which does not read as {}.",
                        match kind {
                            Figure::Duration => "a length of time",
                            Figure::Number => "a number",
                        }
                    ),
                    match kind {
                        Figure::Duration => format!("Write it as a length of time — `{field}: 400ms`."),
                        Figure::Number => format!("Write it as a number — `{field}: \"40\"`."),
                    },
                )),
                None => {}
            }
        }
        if let [low, high] = both[..]
            && low > high
        {
            diags.push(Diagnostic::error(
                PREDICTION,
                span_of(&entry.node, "low").unwrap_or_else(|| entry.key_span.clone()),
                format!("The prediction of '{key}' puts its low above its high."),
                "Write the smaller figure as `low:` and the larger as `high:`.".to_string(),
            ));
        }
    }
}

// ─────────────────────────────────────────────────────────── the envelope

/// Arrivals a second, from a `serving-load`'s `arrivals:`.
fn per_second(arrivals: &Node) -> Option<f64> {
    let n = |k: &str| arrivals.get(k).and_then(text_of).and_then(|t| t.parse::<f64>().ok());
    n("per-second").or_else(|| n("per-minute").map(|m| m / 60.0))
}

/// `serving/a-load-outside-the-envelope`: a note, never a refusal.
fn envelope(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let node = &m.node;
    let Some(planned) = at(node, "revision.planned-for") else {
        return;
    };
    let at_planned = span_of(node, "revision.planned-for").unwrap_or_else(|| planned.span.clone());
    let mut outside: Vec<(Span, String)> = Vec::new();
    let planned_at_once = at(planned, "arrivals.at-once").and_then(text_of).and_then(|t| t.parse::<f64>().ok());
    if let (Some(limit), Some(record)) = (planned_at_once, cat.measurement(&m.name))
        && let Some(driven) = record.get("driven-at-concurrency").and_then(text_of).and_then(|t| t.parse::<f64>().ok())
        && driven > limit
    {
        outside.push((
            span_of(record, "driven-at-concurrency").unwrap_or_else(|| record.span.clone()),
            format!(
                "`measurements/{}.yaml` was driven at {driven} requests at once, and the revision \
                 was planned for {limit} at once: its figures describe a load the plan never saw",
                m.name
            ),
        ));
    }
    if let Some(expects) = node.get("expects") {
        let rate = (
            expects.get("arrivals").and_then(per_second),
            planned.get("arrivals").and_then(per_second),
        );
        if let (Some(now), Some(limit)) = rate
            && now > limit
        {
            outside.push((
                span_of(node, "expects.arrivals").unwrap_or_else(|| expects.span.clone()),
                format!("requests are expected to arrive at {now} a second, and the revision was planned for {limit}"),
            ));
        }
        let once = (
            at(expects, "arrivals.at-once").and_then(text_of).and_then(|t| t.parse::<f64>().ok()),
            planned_at_once,
        );
        if let (Some(now), Some(limit)) = once
            && now > limit
        {
            outside.push((
                span_of(node, "expects.arrivals.at-once").unwrap_or_else(|| expects.span.clone()),
                format!("{now} requests are expected at once, and the revision was planned for {limit}"),
            ));
        }
        for q in quantities(cat.schema) {
            let largest_of = |load: &Node| -> Option<f64> {
                load.get("requests")
                    .and_then(Node::as_list)
                    .into_iter()
                    .flatten()
                    .flat_map(|s| ["in", "out"].map(|side| s.get(side).and_then(|x| x.get(&q))))
                    .flatten()
                    .filter_map(|dist| super::load::largest(dist, &q).map(|(_, _, n)| n))
                    .fold(None, |a: Option<f64>, n| Some(a.map_or(n, |a| a.max(n))))
            };
            if let (Some(now), Some(limit)) = (largest_of(expects), largest_of(planned))
                && now > limit
            {
                outside.push((
                    span_of(node, "expects.requests").unwrap_or_else(|| expects.span.clone()),
                    format!("a request is expected to carry {now} '{q}', and the revision was planned for at most {limit}"),
                ));
            }
        }
    }
    for (span, why) in outside {
        diags.push(
            Diagnostic::note(
                ENVELOPE,
                span,
                format!(
                    "The load is outside the envelope '{}' was planned for: {why}. A load outside \
                     it is reported, never refused: the plan holds for the load it was made for.",
                    m.name
                ),
                "Nothing needs changing to serve it. Plan the next revision for this load — \
                 `revision.planned-for:` — or measure the deployment at it."
                    .to_string(),
            )
            .with_related(at_planned.clone(), "the load the revision was planned for"),
        );
    }
}

// ─────────────────────────────────────────────────────────── device classes

/// A figure's value and provenance, or why it says nothing: `None` for a
/// figure written `unknown` (or with no value, the schema's refusal).
fn figure_value(figure: &Node) -> Option<String> {
    figure.get("value").and_then(text_of).filter(|v| v != "unknown")
}

/// The figures of every device class of every cluster.
fn devices(cat: &Catalogue, diags: &mut Diagnostics) {
    let quotas = choices(cat, "device-request", "quota");
    for (cluster, entry) in cat.clusters().into_iter().flatten() {
        for (class, dev) in entry.node.get("devices").and_then(Node::as_map).into_iter().flatten() {
            let d = &dev.node;
            let formats: Vec<String> = at(d, "facts.number-formats")
                .and_then(text_of)
                .map(|t| t.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default();
            let mut figures: Vec<(String, Span, &Node)> = Vec::new();
            for (format, f) in d.get("compute").and_then(Node::as_map).into_iter().flatten() {
                if !formats.contains(format) {
                    let lists = if formats.is_empty() {
                        "lists no number formats (`facts.number-formats`)".to_string()
                    } else {
                        format!("lists {}", listed(&formats))
                    };
                    diags.push(Diagnostic::error(
                        DEVICE_FIGURE,
                        f.key_span.clone(),
                        format!(
                            "The device class '{class}' of '{cluster}' says how fast it computes in \
                             '{format}', and it {lists}: a speed is given for a number format the \
                             class computes in."
                        ),
                        format!(
                            "Key the figure by a number format the class lists, or add '{format}' to \
                             `facts.number-formats` of '{class}'."
                        ),
                    ));
                }
                if let Some(v) = figure_value(&f.node)
                    && operations_per_second(&v).is_none()
                {
                    diags.push(unreadable(&f.node, f.key_span.clone(), &format!("compute.{format}"), &v, "operations a second — `1979 TFLOP/s`"));
                }
                figures.push((format!("compute.{format}"), f.key_span.clone(), &f.node));
            }
            for (field, reads, shape) in [
                ("memory-bandwidth", bytes_per_second as fn(&str) -> Option<f64>, "bytes a second — `3.35 TB/s`"),
                ("power", watts as fn(&str) -> Option<f64>, "watts — `700 W`"),
            ] {
                if let Some(f) = d.get(field) {
                    if let Some(v) = figure_value(f)
                        && reads(&v).is_none()
                    {
                        let span = span_of(d, field).unwrap_or_else(|| f.span.clone());
                        diags.push(unreadable(f, span, field, &v, shape));
                    }
                    figures.push((field.to_string(), span_of(d, field).unwrap_or_else(|| f.span.clone()), f));
                }
            }
            for (quota, f) in d.get("price").and_then(Node::as_map).into_iter().flatten() {
                if !quotas.contains(quota) {
                    diags.push(Diagnostic::error(
                        PRICE,
                        f.key_span.clone(),
                        format!(
                            "The device class '{class}' of '{cluster}' prices '{quota}' capacity, \
                             which is not a kind of capacity a device is asked for: {}.",
                            listed(&quotas)
                        ),
                        format!("Key each price by {}.", listed(&quotas)),
                    ));
                }
                if let Some(v) = figure_value(&f.node)
                    && money_per_hour(&v).is_none()
                {
                    diags.push(Diagnostic::error(
                        PRICE,
                        f.key_span.clone(),
                        format!(
                            "The device class '{class}' of '{cluster}' prices '{quota}' at `{v}`, \
                             which does not read as money an hour."
                        ),
                        format!("Write what one device costs an hour — `{quota}: {{value: 2.50 USD, …}}` — or `unknown`."),
                    ));
                }
                figures.push((format!("price.{quota}"), f.key_span.clone(), &f.node));
            }
            if let Some(f) = d.get("bought-for") {
                let span = span_of(d, "bought-for").unwrap_or_else(|| f.span.clone());
                if let Some(v) = figure_value(f)
                    && money(&v).is_none()
                {
                    diags.push(Diagnostic::error(
                        PRICE,
                        span.clone(),
                        format!("The device class '{class}' of '{cluster}' was bought for `{v}`, which does not read as money."),
                        "Write what one device cost — `30000 USD` — or `unknown`.".to_string(),
                    ));
                }
                figures.push(("bought-for".to_string(), span, f));
            }
            for (field, span, f) in figures {
                if figure_value(f).is_none() || f.get("provenance").is_some() {
                    continue;
                }
                diags.push(Diagnostic::error(
                    NO_SOURCE,
                    span,
                    format!(
                        "The device class '{class}' of '{cluster}' gives its {field} and does not \
                         say where the figure came from."
                    ),
                    "Say where it came from — `provenance: {source: the vendor's data sheet}` — or \
                     write `unknown`: a figure nobody can trace is a guess."
                        .to_string(),
                ));
            }
        }
    }
}

fn unreadable(figure: &Node, span: Span, field: &str, written: &str, shape: &str) -> Diagnostic {
    let span = span_of(figure, "value").unwrap_or(span);
    Diagnostic::error(
        DEVICE_FIGURE,
        span,
        format!("The device figure `{field}` is `{written}`, which does not read as {shape}."),
        format!("Write it as {shape}, or `unknown`."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: dropping the suffixes fails the second line;
    /// accepting a bare number fails the last.
    #[test]
    fn a_price_reads_as_money_an_hour() {
        assert_eq!(money_per_hour("2.5 USD"), Some((2.5, "USD".into())));
        assert_eq!(money_per_hour("2.5 USD per hour"), Some((2.5, "USD".into())));
        assert_eq!(money_per_hour("2.5 USD/h"), Some((2.5, "USD".into())));
        assert_eq!(money_per_hour("-1 USD"), None);
        assert_eq!(money_per_hour("2.5"), None);
    }

    /// Mutation, measured: reading `kW` as watts fails the second line;
    /// accepting `TB` without `/s` fails the fourth.
    #[test]
    fn device_figures_read_in_their_units() {
        assert_eq!(watts("700 W"), Some(700.0));
        assert_eq!(watts("0.7 kW"), Some(700.0));
        assert_eq!(bytes_per_second("3.35 TB/s"), Some(3.35e12));
        assert_eq!(bytes_per_second("3.35 TB"), None);
        assert_eq!(operations_per_second("1979 TFLOP/s"), Some(1979e12));
        assert_eq!(operations_per_second("400 TOP/s"), Some(400e12));
        assert_eq!(operations_per_second("fast"), None);
    }
}
