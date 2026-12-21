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
//! - **Requirements.** `tool-calling` against the tool-call parsers each
//!   pool's engine lists (`parallel` calls need one to be read at all);
//!   `context-at-least` against the window each served model's row gives
//!   (`capabilities.context-window`); a modality against the quantities the
//!   deployment's work is sized by.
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

/// Each requirement of `demand` against `rd`: requirement → what the
/// deployment offers.
pub fn requirements(demand: &Demand, rd: &ResolvedDeployment, cat: &Catalogue) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut pools: Vec<(&str, &str)> = rd.pools.iter().map(|p| (p.name.as_str(), p.engine.name.as_str())).collect();
    pools.sort();
    if let Some(calls) = demand.requirements.get("tool-calling").filter(|c| c.as_str() != "no") {
        let each: Vec<String> = pools
            .iter()
            .map(|(pool, engine)| {
                let mut parsers: Vec<String> = cat
                    .engine(engine)
                    .and_then(|e| at(e, "parsers.tool-calls"))
                    .and_then(Node::as_map)
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                parsers.sort();
                if parsers.is_empty() {
                    format!("'{pool}' lists no tool-call parser, so calls it writes are not read")
                } else {
                    format!("'{pool}' reads calls with {}", parsers.join(", "))
                }
            })
            .collect();
        out.insert("tool-calling".into(), format!("{calls}: {}", each.join("; ")));
    }
    if let Some(wanted) = demand.requirements.get("context-at-least") {
        let need = tokens(wanted);
        let mut models: Vec<&str> = rd.pools.iter().flat_map(|p| p.models.iter().map(String::as_str)).collect();
        models.sort();
        models.dedup();
        let each: Vec<String> = models
            .iter()
            .map(|m| {
                let window = cat.model(m).and_then(|r| at(r, "capabilities.context-window.value")).and_then(text_of);
                match (need, window.as_deref().and_then(tokens)) {
                    (Some(n), Some(w)) if w >= n => format!("'{m}' serves a window of {} tokens: enough", spread::figure(w as f64)),
                    (Some(_), Some(w)) => format!("'{m}' serves a window of {} tokens: too small", spread::figure(w as f64)),
                    _ => format!("unknown: the row of '{m}' gives no `capabilities.context-window` this can read"),
                }
            })
            .collect();
        out.insert("context-at-least".into(), format!("{wanted}: {}", each.join("; ")));
    }
    let sized_by = sized_by(rd, cat);
    for modality in ["images", "audio", "video", "documents"] {
        if demand.requirements.get(modality).map(String::as_str) == Some("yes") {
            out.insert(
                modality.into(),
                format!(
                    "yes: the deployment's work is sized by {}",
                    if sized_by.is_empty() { "nothing its records say".to_string() } else { sized_by.join(", ") }
                ),
            );
        }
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
