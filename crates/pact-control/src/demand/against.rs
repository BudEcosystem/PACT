//! **A demand against one deployment** (docs/101 §5.1): what a deployment's
//! route makes of a demand's load, and whether it serves what the agent
//! needs. Reported, never refused.
//!
//! - **Rounds.** A round (`route.rounds[]`) repeats its work up to `at-most`
//!   times in one request, and each round adds its `counted-in` quantity
//!   again: that quantity's load per request is the demand's, every figure
//!   multiplied by `at-most`. A round that writes text (`text-tokens`) adds
//!   the tokens a request writes out; `images` and `audio-seconds` add what a
//!   request carries in. `rounds` is keyed `<work>.<quantity>`. A round whose
//!   `at-most` is not a number (a setting that holds one), or whose quantity
//!   the demand did not measure, is listed as not counted.
//! - **Requirements.** Each with a verdict ([`Verdict`]): `met`, `not met`
//!   or `unknown`. `tool-calling` against the reader each pool that answers
//!   turns on (`speaks.tool-calls`), the reading `pact publish` makes too
//!   ([`call_reader`]); `context-at-least` against the window each served
//!   model's row gives (`capabilities.context-window`); a modality against
//!   the quantities the deployment's work is sized by: met when one of them
//!   measures it, unknown when none does. [`of_model`] and [`of_residency`]
//!   hold the same words to a row and a cluster alone, for `pact plan`.
//!
//! Everything is read from the resolved deployment and the catalogue it was
//! compiled from; no engine is named.

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::capability::{self, Lookup};
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Catalogue, at, text_of, words};
use pact_schema::Ty;
use pact_schema::coerce::{Coerced, check as coerce};

use super::{Demand, Spread, spread};
use crate::figures::publish::{CallReader, answering_pools, call_reader};

/// Multiply the load of each round's quantity into `demand.rounds`. Returns,
/// sorted, the rounds that could not be counted and why.
pub fn rounds(demand: &mut Demand, rd: &ResolvedDeployment, cat: &Catalogue) -> Vec<String> {
    let deployment = cat.deployment(&rd.deployment);
    let written = deployment.and_then(|d| at(d, "route.rounds")).and_then(Node::as_list).unwrap_or_default();
    let mut not_counted = Vec::new();
    for round in &rd.route.rounds {
        let line = written.iter().find(|r| r.get("work").and_then(text_of).as_deref() == Some(round.work.as_str()));
        let Some(quantity) = line.and_then(|l| l.get("counted-in")).and_then(text_of) else {
            not_counted.push(format!("{}: the round writes no `counted-in`", round.work));
            continue;
        };
        let Some(times) = round.at_most.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0) else {
            not_counted.push(format!(
                "{}: `at-most: {}` is not a number this deployment's lines give",
                round.work, round.at_most
            ));
            continue;
        };
        let shape = demand.requests.first();
        let base = match quantity.as_str() {
            "text-tokens" => shape.map(|s| s.output),
            "images" => shape.and_then(|s| s.images),
            "audio-seconds" => shape.and_then(|s| s.audio_seconds),
            _ => None,
        };
        let Some(base) = base else {
            not_counted.push(format!("{}: the demand measured no {quantity}", round.work));
            continue;
        };
        demand.rounds.insert(format!("{}.{quantity}", round.work), times_spread(base, times));
    }
    not_counted.sort();
    not_counted
}

fn times_spread(s: Spread, n: f64) -> Spread {
    Spread {
        at_least: s.at_least * n,
        typical: s.typical * n,
        p95: s.p95 * n,
        at_most: s.at_most * n,
        samples: s.samples,
    }
}

/// Whether a requirement is met, as far as the records say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Met,
    Unknown,
    NotMet,
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Met => "met",
            Verdict::Unknown => "unknown",
            Verdict::NotMet => "not met",
        }
    }
}

/// One requirement held to one thing that serves, and in what words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub verdict: Verdict,
    pub says: String,
}

fn held(verdict: Verdict, says: String) -> Held {
    Held { verdict, says }
}

/// The modalities a demand asks for (`needs:` spells them in the plural) and
/// the word a row's `capabilities.modality-in` has for each.
pub const MODALITIES: &[(&str, &str)] = &[("images", "image"), ("audio", "audio"), ("video", "video"), ("documents", "document")];

/// What the row of `model` says of the requirement `word: wanted`; `None`
/// for a word a row says nothing of, or one that asks for nothing.
pub fn of_model(cat: &Catalogue, model: &str, word: &str, wanted: &str) -> Option<Held> {
    let row = cat.model(model);
    let fact = |path: &str| row.and_then(|r| at(r, path));
    match word {
        "context-at-least" => {
            let window = fact("capabilities.context-window.value").and_then(text_of);
            Some(match (tokens(wanted), window.as_deref().and_then(tokens)) {
                (Some(n), Some(w)) if w >= n => held(Verdict::Met, format!("'{model}' serves a window of {} tokens: enough", spread::figure(w as f64))),
                (Some(_), Some(w)) => held(Verdict::NotMet, format!("'{model}' serves a window of {} tokens: too small", spread::figure(w as f64))),
                _ => held(Verdict::Unknown, format!("unknown: the row of '{model}' gives no `capabilities.context-window` this can read")),
            })
        }
        "tool-calling" if wanted != "no" => Some(match fact("capabilities.tool-calling").and_then(text_of).as_deref() {
            Some("none") => held(Verdict::NotMet, format!("the row of '{model}' says it writes no tool calls")),
            Some("single") if wanted == "parallel" => held(Verdict::NotMet, format!("the row of '{model}' says it writes one tool call at a time")),
            Some(w) => held(Verdict::Met, format!("the row of '{model}' says it writes tool calls ({w})")),
            None => held(Verdict::Unknown, format!("unknown: the row of '{model}' gives no `capabilities.tool-calling`")),
        }),
        _ if wanted == "yes" => {
            let (_, taken) = MODALITIES.iter().find(|(asked, _)| *asked == word)?;
            Some(match fact("capabilities.modality-in").map(|n| words(Some(n))) {
                Some(list) if list.iter().any(|m| m == taken) => held(Verdict::Met, format!("the row of '{model}' says it takes {word}")),
                Some(list) => held(Verdict::NotMet, format!("the row of '{model}' says it takes {} and not {word}", list.join(", "))),
                None => held(Verdict::Unknown, format!("unknown: the row of '{model}' gives no `capabilities.modality-in`")),
            })
        }
        _ => None,
    }
}

/// The regions a demand's data stays in, held to where `cluster` is: met in
/// the one region named, not met anywhere else, unknown where the cluster's
/// record says no `region:`.
pub fn of_residency(cat: &Catalogue, cluster: &str, residency: &str) -> Held {
    let asked: Vec<&str> = residency.split(',').map(str::trim).filter(|r| !r.is_empty()).collect();
    match cat.cluster(cluster).and_then(|c| c.get("region")).and_then(text_of) {
        Some(r) if asked.iter().all(|a| *a == r) => held(Verdict::Met, format!("'{cluster}' is in '{r}', where the data stays")),
        Some(r) => held(Verdict::NotMet, format!("'{cluster}' is in '{r}', and the data stays in '{}'", asked.join("' and '"))),
        None => held(Verdict::Unknown, format!("unknown: the record of '{cluster}' says no `region:`, and the data stays in '{}'", asked.join("' and '"))),
    }
}

/// One line of verdicts: the worst first word, then what each says.
fn line(wanted: &str, each: &[Held]) -> String {
    let worst = each.iter().map(|h| h.verdict).max().unwrap_or(Verdict::Unknown);
    let says: Vec<&str> = each.iter().map(|h| h.says.as_str()).collect();
    format!("{wanted}: {}: {}", worst.word(), says.join("; "))
}

/// Each requirement of `demand` against `rd`: requirement → whether the
/// deployment meets it, and what it offers.
pub fn requirements(demand: &Demand, rd: &ResolvedDeployment, cat: &Catalogue) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(calls) = demand.requirements.get("tool-calling").filter(|c| c.as_str() != "no") {
        let each: Vec<Held> = answering_pools(rd)
            .into_iter()
            .map(|p| {
                let (pool, engine) = (&p.name, &p.engine.name);
                match call_reader(cat, rd, p) {
                    CallReader::Reads(r) => held(Verdict::Met, format!("'{pool}' reads calls with {r}")),
                    CallReader::NotListed(r) => held(Verdict::NotMet, format!("'{pool}' names the reader {r}, which '{engine}' does not list")),
                    CallReader::Off(listed) if listed.is_empty() => {
                        held(Verdict::NotMet, format!("'{engine}' lists no tool-call parser, so calls '{pool}' writes are not read"))
                    }
                    CallReader::Off(listed) => held(
                        Verdict::NotMet,
                        format!("the engine lists {}, and '{pool}' does not turn it on (`speaks.tool-calls`)", listed.join(", ")),
                    ),
                    CallReader::NoRecord => held(Verdict::Unknown, format!("unknown: '{engine}' has no record")),
                }
            })
            .collect();
        out.insert("tool-calling".into(), line(calls, &each));
    }
    let mut models: Vec<&str> = rd.pools.iter().flat_map(|p| p.models.iter().map(String::as_str)).collect();
    models.sort();
    models.dedup();
    if let Some(wanted) = demand.requirements.get("context-at-least") {
        let each: Vec<Held> = models.iter().filter_map(|m| of_model(cat, m, "context-at-least", wanted)).collect();
        out.insert("context-at-least".into(), line(wanted, &each));
    }
    let sized_by = sized_by(rd, cat);
    for (modality, one) in MODALITIES {
        if demand.requirements.get(*modality).map(String::as_str) != Some("yes") {
            continue;
        }
        // The quantities are `images`, `audio-seconds`, `video-seconds`, …: a
        // work sized by one of a modality reads it.
        let reads = sized_by.iter().any(|q| q.starts_with(one));
        let each = vec![if reads {
            held(Verdict::Met, format!("the deployment's work is sized by {}", sized_by.join(", ")))
        } else {
            held(
                Verdict::Unknown,
                format!(
                    "the deployment's work is sized by {}, and nothing says it reads {modality}",
                    if sized_by.is_empty() { "nothing its records say".to_string() } else { sized_by.join(", ") }
                ),
            )
        }];
        out.insert((*modality).into(), line("yes", &each));
    }
    out
}

/// The quantities the deployment's work is sized by, as its engines' records
/// say, sorted.
fn sized_by(rd: &ResolvedDeployment, cat: &Catalogue) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for pool in &rd.pools {
        for t in pool.engine.tokens.iter().filter(|t| t.section == "work-kinds") {
            if let Lookup::Listed(token) = capability::lookup(cat, &pool.engine.name, "work-kinds", &t.name) {
                out.extend(words(token.node.get("sized-by")));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A count of tokens as the specification reads one: `32k`, `128000`.
fn tokens(text: &str) -> Option<u64> {
    match coerce(&Node::str(text.trim(), pact_diag::Span::whole_file("a size")), &Ty::Size) {
        Some(Coerced::Size(n)) => Some(n),
        _ => None,
    }
}
