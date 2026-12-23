//! The resolver binds a demand against measured rows (docs/26 §6, docs/101
//! §5.2): a sum over a run on the row's measured table, never a rate
//! inverted.
//!
//! **The run, rebuilt from the demand.** A demand carries spreads, not one
//! trace's steps, so the run summed is the one its spreads bound: `N` steps,
//! `N` the p95 of a session's turns rounded up (one without turns); the
//! prompt of step `k` grows in a straight line from the smallest prompt to
//! the largest (docs/26 §6's `N·P₀ + Δ·N(N−1)/2`), and every answer is the
//! p95 answer. A first reply is read at the p95 prompt, since any request
//! of a session is answered first by its first word.
//!
//! ```text
//! first    = input_seconds(p95) + 1 / output_per_second(p95)
//! run      = Σ_k [ input_seconds(p_k) + c / output_per_second(p_k) ]
//! per-word = 1 / output_per_second(largest p_k)
//! ```
//!
//! **Two bounds, one decides.** The pessimistic bound reads every prompt
//! whole; the optimistic one reads, from the second step on, only what does
//! not repeat the step before (the demand's typical reuse). Both are
//! printed. The pessimistic bound decides unless the row's deployment
//! *guarantees* prefix reuse ([`super::reuse::prefix_reuse`]): reuse that only may
//! happen is never counted on.
//!
//! **Refused, provisional, or bound.** `per-word-under` is checked first,
//! the cheapest and most decisive; then `first-reply-within` against the
//! first reply, and `finishes-within` against the run. A figure nobody
//! measured — an input past the longest one measured, a row with no
//! measurement naming its harness — is unknown, and a promise on an unknown
//! figure cannot be made: refused. A promise the demand only implies (from
//! `feel:`) never refuses: the verdict on it is provisional, and says the
//! line to write. On a refusal, the first other measured row, in name
//! order, that would bind is named.
//!
//! **A statistic is read (phase 6, D12).** A promise is held at a share of
//! requests: the demand's `promises.statistic` (an agent's `limits.measured-at`),
//! else [`PROMISED_WHEN_UNSAID`]. A figure is held at the measurement's
//! `statistic:`. A word is satisfied only when its sum holds on figures at the
//! same or a higher percentile (p50 < p95 < p99): a `p99` figure keeps a `p95`
//! promise, a `p50` one never does. A figure at a lower percentile, at none
//! stated, or a promise held at no percentile (`mean`, `max`) never satisfies
//! it: the word is not refused on a sum that holds, it is **provisional**
//! ([`BindReport::provisional_on`]), and its verdict's `statistic` says which
//! was measured and which promised. A row named as one that would bind keeps
//! every promise at its statistic.

use pact_loader::serving::exposure::{Coverage, PROMISED_WHEN_UNSAID};
use pact_loader::serving::{Catalogue, research, resolve, text_of};
use serde_json::{Value, json};

use super::curve::{Curve, seconds_text};
use super::measured::Measured;
use super::reuse::prefix_reuse;
use super::{BindReport, PrefixReuse};
use crate::demand::Demand;

/// The promise words the sum is held to, in the order they are checked.
pub const CHECKED: [&str; 3] = ["per-word-under", "first-reply-within", "finishes-within"];

/// The run the demand's spreads bound.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run {
    steps: u64,
    smallest: f64,
    largest: f64,
    p95: f64,
    answer: f64,
    reuse: f64,
}

impl Run {
    fn of(demand: &Demand) -> Option<Run> {
        let shapes = &demand.requests;
        if shapes.is_empty() {
            return None;
        }
        let fold = |f: &dyn Fn(&crate::demand::RequestShape) -> f64, pick: fn(f64, f64) -> f64| {
            shapes.iter().map(f).reduce(pick).unwrap_or(0.0)
        };
        let p95 = fold(&|r| r.input.p95.max(r.input.typical), f64::max);
        let smallest = fold(&|r| if r.input.at_least > 0.0 { r.input.at_least } else { r.input.typical }, f64::min);
        let largest = fold(&|r| r.input.at_most.max(r.input.p95), f64::max);
        let answer = fold(&|r| r.output.p95.max(r.output.typical), f64::max);
        let steps = demand
            .turns
            .as_ref()
            .map(|t| t.per_session.p95.max(t.per_session.typical).ceil())
            .filter(|n| n.is_finite() && *n >= 1.0)
            .map_or(1, |n| n as u64);
        Some(Run {
            steps,
            smallest,
            largest: largest.max(smallest),
            p95,
            answer,
            reuse: demand.reuse.map_or(0.0, |r| r.typical.max(0.0)),
        })
    }

    /// The prompt of each step.
    fn prompts(&self) -> Vec<f64> {
        if self.steps <= 1 {
            return vec![self.p95];
        }
        let n = self.steps as f64 - 1.0;
        (0..self.steps)
            .map(|k| self.smallest + (self.largest - self.smallest) * k as f64 / n)
            .collect()
    }
}

/// One bound: the three sums, each `None` when a figure it needs is
/// unknown.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bound {
    first: Option<f64>,
    run: Option<f64>,
    per_word: Option<f64>,
}

fn bound(run: &Run, input: &Curve, output: &Curve, with_reuse: bool) -> Bound {
    let read = |p: f64| if with_reuse { (p - run.reuse).max(1.0) } else { p };
    let prompts = run.prompts();
    let reply = |p: f64, fresh: f64| Some(input.at(fresh)? + 1.0 / positive(output.at(p)?)?);
    // A run's first request has nothing to reuse, so it is read whole.
    let first = match (reply(run.p95, read(run.p95)), prompts.first()) {
        (Some(later), Some(p)) if with_reuse => reply(*p, *p).map(|cold| cold.max(later)),
        (later, _) => later,
    };
    let total = (|| {
        let mut sum = 0.0;
        for (k, p) in prompts.iter().enumerate() {
            let prefill = if k == 0 { *p } else { read(*p) };
            sum += input.at(prefill)? + run.answer / positive(output.at(*p)?)?;
        }
        Some(sum)
    })();
    let largest = prompts.iter().copied().fold(0.0, f64::max);
    let per_word = output.at(largest).and_then(positive).map(|r| 1.0 / r);
    Bound {
        first,
        run: total,
        per_word,
    }
}

fn positive(v: f64) -> Option<f64> {
    (v > 0.0).then_some(v)
}

impl Bound {
    fn of(&self, word: &str) -> Option<f64> {
        match word {
            "per-word-under" => self.per_word,
            "first-reply-within" => self.first,
            _ => self.run,
        }
    }
}

/// The statistic a demand's promises are held at: its `promises.statistic`
/// (an agent's `limits.measured-at`, in a deployment's words), else
/// [`PROMISED_WHEN_UNSAID`].
pub fn promised_statistic(demand: &Demand) -> String {
    demand
        .promises
        .get("statistic")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| PROMISED_WHEN_UNSAID.to_string())
}

/// The verdicts of one bound on the demand's promises, the words it
/// refuses, and the words whose sum holds on figures at a statistic that
/// does not keep the promise's (provisional, never satisfied).
fn verdicts(demand: &Demand, b: &Bound, measured: Option<&str>) -> (Value, Vec<String>, Vec<String>) {
    let mut out = serde_json::Map::new();
    let mut refused = Vec::new();
    let mut provisional = Vec::new();
    let promised_at = promised_statistic(demand);
    let coverage = Coverage::of(measured, &promised_at);
    for word in CHECKED {
        let Some(promised) = demand.promises.get(word) else {
            continue;
        };
        let Some(limit) = crate::duration(promised).map(|d| d.as_secs_f64()) else {
            continue;
        };
        let predicted = b.of(word);
        let holds = predicted.map(|p| p <= limit);
        let implied = demand.implied.iter().any(|w| w == word);
        if holds != Some(true) {
            refused.push(word.to_string());
        } else if !coverage.covers() {
            provisional.push(word.to_string());
        }
        out.insert(
            word.to_string(),
            json!({
                "promised": promised,
                "predicted": predicted.map_or_else(|| "unknown".to_string(), seconds_text),
                "holds": holds,
                "implied": implied,
                "statistic": {
                    "measured": measured,
                    "promised": promised_at,
                    "keeps": coverage.covers(),
                    "says": coverage.says(measured, &promised_at),
                },
            }),
        );
    }
    (Value::Object(out), refused, provisional)
}

fn bound_json(run: Option<&Run>, b: Option<&Bound>, decides: bool, verdicts: Value, why: &str) -> Value {
    let text = |v: Option<f64>| v.map_or_else(|| "unknown".to_string(), seconds_text);
    json!({
        "decides": decides,
        "steps": run.map(|r| r.steps),
        "first-reply": text(b.and_then(|b| b.first)),
        "run": text(b.and_then(|b| b.run)),
        "per-word": text(b.and_then(|b| b.per_word)),
        "verdicts": verdicts,
        "says": why,
    })
}

/// The deployments a row's `served-by` lines name, in the order written.
fn served_by(cat: &Catalogue, row: &str) -> Vec<String> {
    cat.model(row)
        .and_then(|r| r.get("served-by"))
        .and_then(pact_doc::Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(|l| l.get("deployment").and_then(text_of))
        .collect()
}

/// The measurement a row is bound on: the first of its `served-by` lines
/// whose deployment may be bound (`research::bindable`: a research
/// deployment never is) and whose measurement names its harness and sample
/// size, has both tables, and was taken at the deployment's revision as it
/// stands ([`super::measured::taken_at`]).
fn measured_of<'a>(cat: &Catalogue<'a>, row: &str) -> Option<(Measured<'a>, Curve, Curve)> {
    served_by(cat, row)
        .into_iter()
        .filter(|d| research::bindable(cat, d))
        .filter_map(|d| Measured::of(cat, &d))
        .filter(Measured::names_its_measurement)
        .filter(|m| revision_of(cat, &m.deployment).is_none_or(|spec| m.taken_at(&spec).is_ok()))
        .find_map(|m| {
            let (input, output) = (m.input_seconds.clone()?, m.output_per_second.clone()?);
            Some((m, input, output))
        })
}

/// The digest of `deployment`'s revision as the catalogue stands; `None`
/// when it does not resolve, as only a catalogue that does not check has
/// one that does not.
pub fn revision_of(cat: &Catalogue, deployment: &str) -> Option<String> {
    let merged = resolve::merged(cat).into_iter().find(|m| !m.is_fixture && m.name == deployment)?;
    let rd = pact_loader::serving::resolved::resolve(cat, &merged, None).ok()?;
    Some(pact_loader::serving::resolved::json::digest(&rd))
}

fn reuse_of(cat: &Catalogue, deployment: &str) -> (PrefixReuse, String) {
    let merged = resolve::merged(cat).into_iter().find(|m| !m.is_fixture && m.name == deployment);
    match merged.and_then(|m| pact_loader::serving::resolved::resolve(cat, &m, None).ok()) {
        Some(rd) => prefix_reuse(&rd),
        None => (PrefixReuse::None, format!("'{deployment}' does not resolve, so no reuse is counted on")),
    }
}

/// Bind `demand` against `row` alone, naming no other.
fn bind_one(demand: &Demand, cat: &Catalogue, row: &str) -> BindReport {
    let agent = demand.agent.clone().unwrap_or_else(|| demand.workspace.clone());
    let run = Run::of(demand);
    let deployments = served_by(cat, row);
    if !deployments.is_empty() && !deployments.iter().any(|d| research::bindable(cat, d)) {
        // Research is never bound, whatever its figures say.
        let unknown = Bound {
            first: None,
            run: None,
            per_word: None,
        };
        let (v, _, _) = verdicts(demand, &unknown, None);
        let words: Vec<String> = CHECKED.iter().filter(|w| demand.promises.contains_key(**w)).map(|w| (*w).to_string()).collect();
        let why = format!(
            "'{row}' is served only by {}, which nothing may bind until the research that keeps it from being bound is lifted",
            deployments.iter().map(|d| format!("'{d}'")).collect::<Vec<_>>().join(" and ")
        );
        let mut report = finish(
            agent,
            row,
            (words, Vec::new()),
            demand,
            bound_json(run.as_ref(), None, true, v.clone(), &why),
            bound_json(run.as_ref(), None, false, v, &why),
        );
        report.binds = false;
        return report;
    }
    let Some((m, input, output)) = measured_of(cat, row) else {
        let unknown = Bound {
            first: None,
            run: None,
            per_word: None,
        };
        let (v, refused, provisional) = verdicts(demand, &unknown, None);
        let why = format!("'{row}' has no measurement naming its harness and sample size and taken at the revision serving it: every figure is unknown");
        return finish(
            agent,
            row,
            (refused, provisional),
            demand,
            bound_json(run.as_ref(), None, true, v.clone(), &why),
            bound_json(run.as_ref(), None, false, v, &why),
        );
    };
    let (reuse, why_reuse) = reuse_of(cat, &m.deployment);
    let guaranteed = reuse == PrefixReuse::Guaranteed;
    let (pess, opt) = match &run {
        Some(r) => (Some(bound(r, &input, &output, false)), Some(bound(r, &input, &output, true))),
        None => (None, None),
    };
    let none = Bound {
        first: None,
        run: None,
        per_word: None,
    };
    let statistic = m.statistic.as_deref();
    let (vp, refused_p, provisional_p) = verdicts(demand, pess.as_ref().unwrap_or(&none), statistic);
    let (vo, refused_o, provisional_o) = verdicts(demand, opt.as_ref().unwrap_or(&none), statistic);
    let refused = if guaranteed { (refused_o, provisional_o) } else { (refused_p, provisional_p) };
    let source = m.file();
    let pessimistic = bound_json(
        run.as_ref(),
        pess.as_ref(),
        !guaranteed,
        vp,
        &format!("every prompt read whole, on the figures of {source}"),
    );
    let optimistic = bound_json(
        run.as_ref(),
        opt.as_ref(),
        guaranteed,
        vo,
        &format!("each prompt after the first read only past what repeats the one before; reuse is {}: {why_reuse}", reuse.word()),
    );
    finish(agent, row, refused, demand, pessimistic, optimistic)
}

/// The report of one row: `words` are the words refused and the words
/// provisional on a statistic, of the bound that decides.
fn finish(agent: String, row: &str, words: (Vec<String>, Vec<String>), demand: &Demand, pessimistic: Value, optimistic: Value) -> BindReport {
    let (mut refused, mut provisional_on) = words;
    refused.sort();
    provisional_on.sort();
    let compared = CHECKED.iter().any(|w| demand.promises.contains_key(*w) && demand.implied.iter().any(|i| i == w));
    let binds = refused.iter().all(|w| demand.implied.iter().any(|i| i == w));
    BindReport {
        agent,
        row: Some(row.to_string()),
        binds,
        provisional: compared || !provisional_on.is_empty(),
        pessimistic,
        optimistic,
        refused_on: refused,
        would_bind: None,
        provisional_on,
    }
}

/// Every row with a measurement it can be bound on, in name order.
pub fn measured_rows(cat: &Catalogue) -> Vec<String> {
    let mut rows: Vec<String> = cat
        .models()
        .into_iter()
        .flatten()
        .map(|(name, _)| name.clone())
        .filter(|name| measured_of(cat, name).is_some())
        .collect();
    rows.sort();
    rows
}

/// docs/26 §6 on measured rows: bind `demand` against `row` (the demand's
/// own model when `None`); on a refusal, name the first other measured row,
/// in name order, that would bind — and keep every promise at the statistic
/// it is promised at (D12), so a row whose figures hold at a lower
/// percentile is never named.
pub fn bind(demand: &Demand, cat: &Catalogue, row: Option<&str>) -> BindReport {
    let row = row.map_or_else(|| demand.model.clone(), str::to_string);
    let mut report = bind_one(demand, cat, &row);
    if !report.binds {
        report.would_bind = measured_rows(cat).into_iter().filter(|r| *r != row).find(|r| {
            let other = bind_one(demand, cat, r);
            other.binds && other.provisional_on.is_empty()
        });
    }
    report
}

/// A bind report as one JSON document, keys in one order, every list
/// sorted.
pub fn report_json(r: &BindReport) -> Value {
    let mut refused = r.refused_on.clone();
    refused.sort();
    json!({
        "agent": r.agent,
        "row": r.row,
        "binds": r.binds,
        "provisional": r.provisional,
        "provisional-on": r.provisional_on,
        "refused-on": refused,
        "would-bind": r.would_bind,
        "pessimistic": r.pessimistic,
        "optimistic": r.optimistic,
    })
}
