//! What a call costs on a catalogue row: the row's own `cost:` block over the
//! quantities that were counted (docs/101 §10, price 11). Three ports answer
//! `tests/conformance/prices.json` alike; this one is what `pact demand` says a
//! traced run costs with ([`traced`]).
//!
//! 1. **Text.** A row that writes any per-million price needs both
//!    `input-per-mtok` and `output-per-mtok`. A prompt longer than
//!    `long-prompt.above-tokens` is billed wholly at that tier. Else, where the
//!    row writes `per.text-tokens`, every prompt and completion token is that
//!    price. Else text is not billed.
//! 2. **A cache.** Tokens it served cost the row's cache-read price: the
//!    per-million one, or `per.cached-text-tokens` beside either text price.
//!    Tokens written into it cost `cache-write-per-mtok`. Without such a
//!    price, or when the provider did not say what its cache served, they cost
//!    what plain input costs. A long-prompt tier has its own cache prices, or
//!    its input price.
//! 3. **Units.** Each other quantity written under `per` costs its price
//!    times its count. A quantity priced and not counted leaves the call
//!    unpriced, whatever it carried. So does an unknown price for something
//!    counted above zero.
//! 4. **Something `per` does not write**, counted above zero, is covered by
//!    the text price when the row has one. Otherwise the call is unpriced.
//! 5. A row with no price at all, or prices in two currencies, prices
//!    nothing.
//!
//! A number with no currency is in USD. Anything that does not read as a price
//! is one nobody knows, and unknown is never zero. The first reason found, in
//! the order above and then in the schema's order of quantities, is the one
//! said.

use std::collections::{BTreeMap, BTreeSet};

use pact_doc::Node;
use pact_loader::serving::exposure::money;
use pact_loader::serving::text_of;

use crate::demand::spread;
use crate::demand::trace::{TraceRun, TraceStep};

const INPUT: &str = "input-per-mtok";
const OUTPUT: &str = "output-per-mtok";
const CACHE_READ: &str = "cache-read-per-mtok";
const CACHE_WRITE: &str = "cache-write-per-mtok";
const PER_MILLION: [&str; 4] = [INPUT, OUTPUT, CACHE_READ, CACHE_WRITE];
const LONG_PROMPT: &str = "long-prompt";
/// Text, told by a call's token figures and never by an entry of
/// `quantities`.
const TEXT: &str = "text-tokens";
const CACHED: &str = "cached-text-tokens";
const IMAGES: &str = "images";
const AUDIO: &str = "audio-seconds";
const MILLION: f64 = 1e6;

/// What one call carried.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counted {
    /// Every token carried in: plain input, cache reads and cache writes.
    pub prompt: u64,
    pub completion: u64,
    /// Prompt tokens a provider's cache served; `None` when it did not say,
    /// which is not zero.
    pub cache_read: Option<u64>,
    /// Prompt tokens written into that cache; `None` when it did not say.
    pub cache_write: Option<u64>,
    /// What else was carried, by the schema's quantity names. Tokens are the
    /// figures above, never entries here.
    pub quantities: BTreeMap<String, f64>,
    /// The quantity names that were counted: one that is here and not in
    /// `quantities` came to nothing.
    pub counts: BTreeSet<String>,
}

/// What it cost, or why nobody can say.
#[derive(Debug, Clone, PartialEq)]
pub enum Bill {
    Priced { money: f64, currency: String },
    Unpriced { reason: String },
}

/// What the traced runs of one agent cost on a row, or why nobody can say.
#[derive(Debug, Clone, PartialEq)]
pub enum Costs {
    /// The median run and the dearest one.
    Known { typical: f64, most: f64, currency: String },
    Unknown { reason: String },
}

/// `(amount, currency)` of a price as written; `None` for one nobody knows.
fn price(written: Option<&Node>) -> Option<(f64, String)> {
    let text = text_of(written?)?;
    money(&text).or_else(|| {
        let bare = text.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)?;
        Some((bare, "USD".to_string()))
    })
}

fn known(block: Option<&Node>, key: &str, shown: &str) -> Result<f64, String> {
    price(block.and_then(|b| b.get(key)))
        .map(|(amount, _)| amount)
        .ok_or_else(|| format!("no price is known for `{shown}{key}`"))
}

fn counted_in(name: &str, counts: &BTreeSet<String>) -> Result<(), String> {
    if counts.contains(name) {
        return Ok(());
    }
    Err(format!("the row prices `{name}`, which is not counted"))
}

/// `names` in `order`, any it does not hold last.
fn in_order<'a>(names: impl Iterator<Item = &'a String>, order: &[String]) -> Vec<&'a str> {
    let mut names: Vec<&str> = names.map(String::as_str).collect();
    names.sort_by_key(|n| (order.iter().position(|o| o == n).unwrap_or(order.len()), *n));
    names
}

/// A `cost:` block, its parts told apart.
struct Row<'a> {
    cost: &'a Node,
    per: Option<&'a Node>,
    /// The names written under `per`, in the schema's order.
    units: Vec<&'a str>,
    currency: String,
}

impl<'a> Row<'a> {
    fn of(cost: Option<&'a Node>, order: &[String]) -> Result<Row<'a>, String> {
        let no_price = || "the row writes no price".to_string();
        let cost = cost.ok_or_else(no_price)?;
        let per = cost.get("per");
        let units = in_order(per.and_then(Node::as_map).into_iter().flat_map(|m| m.keys()), order);
        let mut currencies: Vec<String> = [Some(cost), cost.get(LONG_PROMPT)]
            .into_iter()
            .flat_map(|block| PER_MILLION.map(|key| price(block.and_then(|b| b.get(key)))))
            .chain(units.iter().map(|name| price(per.and_then(|p| p.get(name)))))
            .flatten()
            .map(|(_, currency)| currency)
            .collect();
        currencies.sort();
        currencies.dedup();
        match currencies.as_slice() {
            [] => Err(no_price()),
            [one] => Ok(Row { cost, per, units, currency: one.clone() }),
            several => Err(format!("the row is priced in {}", several.join(" and "))),
        }
    }

    fn has(&self, name: &str) -> bool {
        self.units.contains(&name)
    }

    fn per_million(&self) -> bool {
        PER_MILLION.iter().chain(&[LONG_PROMPT]).any(|key| self.cost.get(key).is_some())
    }

    /// What the tokens cost, cache and all.
    fn text(&self, counted: &Counted) -> Result<f64, String> {
        let read = counted.cache_read.unwrap_or(0);
        let written = counted.cache_write.unwrap_or(0);
        let plain = counted.prompt.saturating_sub(read).saturating_sub(written);
        let mut cached_by_unit = self.has(CACHED);
        let (into, out_of, mut reading, mut writing);
        if self.per_million() {
            let tier = self.cost.get(LONG_PROMPT);
            let above = tier
                .and_then(|t| t.get("above-tokens"))
                .and_then(text_of)
                .and_then(|t| t.parse::<u64>().ok())
                .filter(|n| *n >= 1);
            let (block, shown) = if above.is_some_and(|n| counted.prompt > n) {
                cached_by_unit = false;
                (tier, "long-prompt.")
            } else {
                (Some(self.cost), "")
            };
            into = known(block, INPUT, shown)? / MILLION;
            out_of = known(block, OUTPUT, shown)? / MILLION;
            (reading, writing) = (into, into);
            if block.is_some_and(|b| b.get(CACHE_READ).is_some()) {
                cached_by_unit = false;
                if read > 0 {
                    reading = known(block, CACHE_READ, shown)? / MILLION;
                }
            }
            if written > 0 && block.is_some_and(|b| b.get(CACHE_WRITE).is_some()) {
                writing = known(block, CACHE_WRITE, shown)? / MILLION;
            }
        } else {
            into = if self.has(TEXT) {
                counted_in(TEXT, &counted.counts)?;
                if counted.prompt > 0 || counted.completion > 0 { known(self.per, TEXT, "per.")? } else { 0.0 }
            } else {
                0.0
            };
            (out_of, reading, writing) = (into, into, into);
        }
        if cached_by_unit {
            counted_in(CACHED, &counted.counts)?;
            if read > 0 {
                reading = known(self.per, CACHED, "per.")?;
            }
        }
        Ok(plain as f64 * into + counted.completion as f64 * out_of + read as f64 * reading + written as f64 * writing)
    }
}

/// What `counted` costs on `cost`, a row's `cost:` block (`None` when the row
/// has none). `order` is the schema's order of quantities
/// (`pact_loader::serving::quantities`).
pub fn bill(cost: Option<&Node>, counted: &Counted, order: &[String]) -> Bill {
    match total(cost, counted, order) {
        Ok((money, currency)) => Bill::Priced { money, currency },
        Err(reason) => Bill::Unpriced { reason },
    }
}

fn total(cost: Option<&Node>, counted: &Counted, order: &[String]) -> Result<(f64, String), String> {
    let row = Row::of(cost, order)?;
    let mut total = row.text(counted)?;
    let is_text = |name: &str| name == TEXT || name == CACHED;
    for name in row.units.iter().filter(|n| !is_text(n)) {
        counted_in(name, &counted.counts)?;
        let count = counted.quantities.get(*name).copied().unwrap_or(0.0);
        if count > 0.0 {
            total += known(row.per, name, "per.")? * count;
        }
    }
    if !row.per_million() && !row.has(TEXT) {
        for name in in_order(counted.quantities.keys(), order) {
            if !row.has(name) && !is_text(name) && counted.quantities[name] > 0.0 {
                return Err(format!("the call carried `{name}`, which the row writes no price for"));
            }
        }
    }
    Ok((total, row.currency))
}

/// What one step of a trace carried, of the quantities in `counts`. A trace
/// says how much of a prompt repeats the step before, which is not what a
/// provider's cache billed, so no cache is said to have served anything and
/// every prompt token bills at the input price.
fn carried(step: &TraceStep, counts: &BTreeSet<String>) -> Counted {
    let quantities = [(IMAGES, step.images.map(|n| n as f64)), (AUDIO, step.audio_seconds)];
    Counted {
        prompt: step.prompt_tokens,
        completion: step.completion_tokens,
        quantities: quantities.into_iter().filter_map(|(name, n)| Some((name.to_string(), n?))).collect(),
        counts: counts.clone(),
        ..Counted::default()
    }
}

/// What `runs` cost on a row priced by `cost`: each step billed as the call it
/// was, and each run the sum of its steps. One step nobody can price leaves the
/// whole answer unknown, said with the step and its case.
///
/// A trace writes `images` and `audio-seconds` where there were some, so runs
/// that say one anywhere counted it everywhere, as the demand read from them
/// has it, and runs that never do are runs nobody counted it in.
pub fn traced<'a>(cost: Option<&Node>, runs: impl Iterator<Item = &'a TraceRun>, order: &[String]) -> Costs {
    let runs: Vec<&TraceRun> = runs.filter(|r| !r.steps.is_empty()).collect();
    let says = |of: fn(&TraceStep) -> bool| runs.iter().flat_map(|r| &r.steps).any(of);
    let counts: BTreeSet<String> =
        [(TEXT, true), (CACHED, true), (IMAGES, says(|s| s.images.is_some())), (AUDIO, says(|s| s.audio_seconds.is_some()))]
            .into_iter()
            .filter(|(_, counted)| *counted)
            .map(|(name, _)| name.to_string())
            .collect();
    let mut totals = Vec::new();
    let mut currency = String::new();
    for run in runs {
        let mut sum = 0.0;
        for step in &run.steps {
            match bill(cost, &carried(step, &counts), order) {
                Bill::Priced { money, currency: of } => {
                    sum += money;
                    currency = of;
                }
                Bill::Unpriced { reason } => {
                    return Costs::Unknown { reason: format!("step {} of case '{}': {reason}", step.step, run.case) };
                }
            }
        }
        totals.push(sum);
    }
    match spread::of(&totals) {
        Some(s) => Costs::Known { typical: s.typical, most: s.at_most, currency },
        None => Costs::Unknown { reason: "no run was traced".to_string() },
    }
}
