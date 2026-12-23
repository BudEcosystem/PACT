//! **Load, admission and promises** of the serving extension (docs/101, docs/102).
//!
//! Admission's memory line, the promises a deployment makes and whether its
//! work can be measured by them, and the load it was planned for (docs/101
//! §4.9, §4.12).
//!
//! | Rule | Research rule | Fires when |
//! |---|---|---|
//! | `serving/admission-with-no-memory-line` | 9 | an engine running the deployment lists a kept-state token with `grows: yes` — for a kind the deployment keeps, or one the engine keeps on its own — and `route.admits` draws no `memory-under` line; or `memory-under` is not a share of memory above nothing and no more than all of it |
//! | `serving/a-load-that-does-not-say-what-sizes-it` | docs/101 §4.12b | `expects:` is written, and a quantity some reached work's engine token is `sized-by` appears in no request shape's `in:` or `out:` |
//! | `serving/more-per-call-than-the-engine-takes` | docs/101 §4.12b | a request shape carries more of a quantity (its largest figure) than the reached work's engine token takes in one call (`per-call-at-most`), and `route.splits` does not split it into calls that fit |
//! | `serving/work-counted-in-another-unit` | docs/101 §4.2 | a reached work says a `counted-in` other than the one the engine token for its kind says, so a figure per unit of the one would be read as one of the other. Where either is not written, nothing is decided |
//! | `serving/a-promise-this-work-cannot-be-measured-by` | docs/101 §4.12d | `per-word-under` where no work the caller hears streams `tokens`; `keeps-pace` where none streams `audio` or is sized by `audio-seconds`. `first-reply-within` where every work the caller hears streams nothing is a note: it measures the whole answer |
//! | `serving/a-quantity-that-does-not-read` | — | a value of a request's size (`typical`, `p95`, `at-least`, `at-most`) or a promised rate (`rate-at-least`) that does not read; `expects.turns.per-session` that is not a count of requests above nothing (or a spread `2-6` of two); a request shape's `share` that is not a fraction above nothing and at most 1, or shares that, all written, do not add up to 1 |
//! | `serving/a-pace-slower-than-real-time` | docs/101 §4.12d | `promises.keeps-pace` that does not read as a ratio, or is below 1.0 |
//! | `serving/a-distribution-out-of-order` | — | a request size whose figures are not in order: `at-least` ≤ `typical` ≤ `p95` ≤ `at-most` |
//!
//! A check that compares a size with a limit reads the largest figure the
//! distribution gives ([`largest`]): `at-most`, else `p95`, else `typical`,
//! else `at-least` — and, the figures being in order, that is the largest of
//! them all.
//!
//! `spec/serving-fit.yaml` holds the readings: `quantities:` and `rates:` for
//! [`amount`] and [`rate`], `pace:` for [`pace`], `admission:` for [`needs_a_memory_line`] and
//! [`memory_line`]. A unit test below holds each reader to its rows.
//!
//! What an engine does is read from its record, and the plugins installed into
//! it, through [`capability::lookup_under`](super::capability::lookup_under)
//! under each pool's key, never from its name. A
//! decision made on a `baseline` record is reported, not enforced
//! ([`decide_on`]). Where a reached work's engine has no record or does not
//! list its kind, the rules that need the record say nothing: that is
//! `serving/an-engine-that-cannot`'s to say.
//!
//! The quantities are the sixteen words of the `&quantities` list in
//! `spec/schema.yaml`, read through [`quantities`]: nothing here keeps its own
//! copy of them. Only `image-size`, the one quantity that is not a single
//! number, is named.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

use super::capability::{Key, Lookup, Token, available, lookup_under};
use super::route::{Graph, pools_running};
use super::{Basis, Catalogue, Merged, at, decide_on, quantities, span_of, text_of, words};

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    for deployment in resolved {
        let node = &deployment.node;
        admission(cat, node, diags);
        unreadable(cat, node, diags);
        load_figures(cat, node, diags);
        let Some(graph) = Graph::of(node) else {
            continue;
        };
        let Some(done) = reached_work(cat, node, &graph) else {
            continue;
        };
        counted_otherwise(node, &done, diags);
        unsized_load(cat, node, &done, diags);
        too_much_per_call(cat, node, &done, diags);
        unmeasurable(node, &graph, &done, diags);
    }
}

// ─────────────────────────────────────────────────────────── readings

/// One value of a request's size, read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    /// A number of the quantity's own unit.
    Number(f64),
    /// A picture's width and height in pixels (`image-size`).
    Picture { width: u64, height: u64 },
}

/// A value of `quantity` as written in a request shape, or why it does not
/// read (`spec/serving-fit.yaml` `quantities:`).
pub fn amount(quantity: &str, written: &str) -> Result<Amount, String> {
    let written = written.trim();
    if quantity == "image-size" {
        let picture = "a picture's size is a width by a height: `1024x1024`";
        let Some((w, h)) = written.split_once('x') else {
            return Err(if written.contains('X') {
                "written with a small `x`: `1024x1024`".into()
            } else {
                picture.into()
            });
        };
        if written.contains(char::is_whitespace) {
            return Err("written with no spaces: `1024x1024`".into());
        }
        let side = |s: &str| -> Result<u64, String> {
            if !s.chars().all(|c| c.is_ascii_digit()) || s.is_empty() {
                return Err(if s.parse::<f64>().is_ok() {
                    "a picture is a whole number of pixels each way".into()
                } else {
                    picture.into()
                });
            }
            match s.parse::<u64>() {
                Ok(0) => Err("a picture is at least one pixel each way".into()),
                Ok(n) => Ok(n),
                Err(_) => Err("a number too big to count with".into()),
            }
        };
        return Ok(Amount::Picture {
            width: side(w)?,
            height: side(h)?,
        });
    }
    if written.contains('x') && written.split('x').all(|s| s.parse::<f64>().is_ok()) {
        return Err("only a picture's size is a width by a height".into());
    }
    match written.parse::<f64>() {
        Ok(n) if n.is_nan() => Err("not a number".into()),
        Ok(n) if n.is_infinite() => Err("a number too big to count with".into()),
        Ok(n) if n < 0.0 => Err("a request never carries less than nothing".into()),
        Ok(n) => Ok(Amount::Number(n)),
        Err(_) if written.starts_with(|c: char| c.is_ascii_digit()) => Err(format!(
            "a quantity is a bare number in its own unit; `{quantity}` already says what it counts"
        )),
        Err(_) => Err("not a number".into()),
    }
}

/// What a rate is counted over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Per {
    Second,
    Minute,
    Hour,
}

/// A promised rate, read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub count: f64,
    pub per: Per,
    /// `per stream`: each stream keeps the rate on its own.
    pub per_stream: bool,
}

impl Rate {
    /// The rate, per second.
    pub fn per_second(&self) -> f64 {
        self.count
            / match self.per {
                Per::Second => 1.0,
                Per::Minute => 60.0,
                Per::Hour => 3600.0,
            }
    }
}

/// A rate as written under `rate-at-least`, or why it does not read
/// (`spec/serving-fit.yaml` `rates:`).
pub fn rate(written: &str) -> Result<Rate, String> {
    let parts: Vec<&str> = written.split_whitespace().collect();
    let shape = "a rate is a count per length of time: `20 per minute`";
    let Some(first) = parts.first() else {
        return Err(shape.into());
    };
    if first.contains('/') {
        return Err("written with the word `per`: `20 per minute`".into());
    }
    let Some(count) = first.parse::<f64>().ok().filter(|n| !n.is_nan()) else {
        return Err(shape.into());
    };
    if parts.len() == 1 {
        return Err("a rate says what it is counted over: `20 per minute`".into());
    }
    if parts.get(1) != Some(&"per") || parts.len() < 3 {
        return Err(shape.into());
    }
    let per = match parts[2] {
        "second" => Per::Second,
        "minute" => Per::Minute,
        "hour" => Per::Hour,
        "seconds" | "minutes" | "hours" => {
            return Err("the length of time is one word, singular: `per minute`".into());
        }
        _ => return Err("counted per second, per minute or per hour".into()),
    };
    let per_stream = match &parts[3..] {
        [] => false,
        ["per", "stream"] => true,
        _ => {
            return Err(
                "the only thing a rate is counted per, after its length of time, is `per stream`"
                    .into(),
            );
        }
    };
    if count <= 0.0 {
        return Err("a rate of nothing promises nothing".into());
    }
    if count.is_infinite() {
        return Err("a number too big to count with".into());
    }
    Ok(Rate {
        count,
        per,
        per_stream,
    })
}

/// Whether a kept-state token that says `grows:` this (`None` when it does not
/// say) needs admission to draw a memory line (`spec/serving-fit.yaml`
/// `admission:`).
pub fn needs_a_memory_line(grows: Option<bool>) -> bool {
    grows == Some(true)
}

/// `memory-under` as written, or why it is not a memory line
/// (`spec/serving-fit.yaml` `admission:`).
pub fn memory_line(written: &str) -> Result<f64, String> {
    match written.trim().parse::<f64>() {
        Ok(n) if n.is_nan() => Err("not a number".into()),
        Ok(n) if n > 1.0 => Err("a share of memory is no more than all of it".into()),
        Ok(n) if n < 0.0 => Err("a share of memory is never below nothing".into()),
        Ok(0.0) => Err("a line at nothing lets no request in".into()),
        Ok(n) => Ok(n),
        Err(_) => Err("not a number".into()),
    }
}

fn yes(node: Option<&Node>) -> Option<bool> {
    match node.and_then(text_of)?.as_str() {
        "yes" | "true" => Some(true),
        "no" | "false" => Some(false),
        _ => None,
    }
}

// ─────────────────────────────────────────────────────────── admission

/// `serving/admission-with-no-memory-line` (research rule 9, as docs/101
/// §4.12i reads it for every family).
fn admission(cat: &Catalogue, node: &Node, diags: &mut Diagnostics) {
    let Some(route) = node.get("route") else {
        return;
    };
    if let Some(line) = route.get("admits").and_then(|a| a.get("memory-under")) {
        if let Some(written) = text_of(line)
            && let Err(why) = memory_line(&written)
        {
            diags.push(Diagnostic::error(
                "serving/admission-with-no-memory-line",
                span_of(node, "route.admits.memory-under").unwrap_or_else(|| line.span.clone()),
                format!(
                    "`memory-under: {written}` is not a line admission can hold to: {why}."
                ),
                "Write the share of memory above which no new request is let in, above 0 and \
                 no more than 1 — `memory-under: 0.9`."
                    .to_string(),
            ));
        }
        return;
    }
    let kept: Vec<String> = node
        .get("keeps")
        .and_then(Node::as_map)
        .map(|m| m.values().filter_map(|e| e.node.get("kind").and_then(text_of)).collect())
        .unwrap_or_default();
    // (engine, kept kind, basis), for every cache that grows.
    let mut growing: Vec<(String, String, Basis)> = Vec::new();
    for (_, pool) in node.get("pools").and_then(Node::as_map).into_iter().flatten() {
        if yes(pool.node.get("outside")) == Some(true) {
            continue; // run by somebody else, admitted by them
        }
        let Some(engine) = pool.node.get("engine").and_then(text_of) else {
            continue;
        };
        let key = Key::of_pool(&pool.node);
        for kind in &kept {
            if let Lookup::Listed(token) = lookup_under(cat, &key, "keeps", kind)
                && needs_a_memory_line(yes(token.node.get("grows")))
            {
                growing.push((engine.clone(), kind.clone(), token.basis));
            }
        }
        // What the engine keeps on its own: every kept-state token it, or a
        // plugin installed into it, lists.
        for kind in available(cat, &key, "keeps") {
            if let Lookup::Listed(token) = lookup_under(cat, &key, "keeps", kind)
                && needs_a_memory_line(yes(token.node.get("grows")))
            {
                growing.push((engine.clone(), kind.to_string(), token.basis));
            }
        }
    }
    let Some((engine, kind, _)) = growing.first().cloned() else {
        return;
    };
    // Decided on the firmest record: a baseline decides only when every
    // record saying so is one.
    let basis = if growing.iter().all(|(_, _, b)| *b == Basis::Baseline) {
        Basis::Baseline
    } else {
        Basis::Exact
    };
    let span = span_of(node, "route.admits")
        .or_else(|| span_of(node, "route"))
        .unwrap_or_else(|| route.span.clone());
    diags.push(decide_on(
        basis,
        Diagnostic::error(
            "serving/admission-with-no-memory-line",
            span,
            format!(
                "'{engine}' keeps '{kind}', which grows with the requests in flight, and this \
                 route's `admits:` draws no memory line, so requests are let in until memory \
                 runs out."
            ),
            "Add `admits: {memory-under: 0.9}` under `route` — the share of memory above which \
             no new request is let in."
                .to_string(),
        ),
    ));
}

// ─────────────────────────────────────────────────────────── values that do not read

/// `serving/a-quantity-that-does-not-read`: every value of every request
/// shape's sizes, and every promised rate.
fn unreadable(cat: &Catalogue, node: &Node, diags: &mut Diagnostics) {
    let vocabulary = quantities(cat.schema);
    for (i, _) in shapes(node).iter().enumerate() {
        for side in ["in", "out"] {
            for q in &vocabulary {
                for value in ["typical", "p95", "at-least", "at-most"] {
                    let path = format!("expects.requests.{i}.{side}.{q}.{value}");
                    let Some(written) = at(node, &path).and_then(text_of) else {
                        continue;
                    };
                    if let Err(why) = amount(q, &written) {
                        diags.push(Diagnostic::error(
                            "serving/a-quantity-that-does-not-read",
                            span_of(node, &path).unwrap_or_else(|| node.span.clone()),
                            format!("`{value}: {written}` under '{q}' does not read: {why}."),
                            if q == "image-size" {
                                format!("Write the width by the height in pixels — `{value}: 1024x1024`.")
                            } else {
                                format!("Write a bare number of '{q}' — `{value}: 600`.")
                            },
                        ));
                    }
                }
            }
        }
    }
    let rates = node.get("promises").and_then(|p| p.get("rate-at-least"));
    for q in &vocabulary {
        let path = format!("promises.rate-at-least.{q}");
        let Some(written) = rates.and_then(|r| r.get(q)).and_then(text_of) else {
            continue;
        };
        if let Err(why) = rate(&written) {
            diags.push(Diagnostic::error(
                "serving/a-quantity-that-does-not-read",
                span_of(node, &path).unwrap_or_else(|| node.span.clone()),
                format!("The rate `{written}` promised for '{q}' does not read: {why}."),
                format!(
                    "Write a count per second, minute or hour — `{q}: 20 per minute`, or \
                     `{q}: 30 per second per stream` for each stream on its own."
                ),
            ));
        }
    }
}

/// A promised pace, as `spec/serving-fit.yaml` `pace:` reads it: a ratio
/// to real time, at least 1.0.
pub fn pace(written: &str) -> Result<f64, String> {
    let Some(n) = written.trim().parse::<f64>().ok().filter(|n| !n.is_nan()) else {
        return Err("a pace is a ratio to real time, written as a number — `1.2`".into());
    };
    if n < 1.0 {
        return Err(
            "a pace below 1.0 handles sound slower than it arrives, so a live stream falls behind"
                .into(),
        );
    }
    if n.is_infinite() {
        return Err("a number too big to count with".into());
    }
    Ok(n)
}

/// The figures of a distribution, smallest first, as they must be ordered.
const ORDER: [&str; 4] = ["at-least", "typical", "p95", "at-most"];

/// The largest figure a distribution of `quantity` gives, as `(which, as
/// written, read)`: the largest of the figures that read. `None` when none
/// does, or the quantity is not a count.
pub fn largest(distribution: &Node, quantity: &str) -> Option<(&'static str, String, f64)> {
    ORDER
        .iter()
        .filter_map(|which| {
            let written = distribution.get(which).and_then(text_of)?;
            match amount(quantity, &written) {
                Ok(Amount::Number(n)) => Some((*which, written, n)),
                _ => None,
            }
        })
        .fold(None, |best: Option<(&'static str, String, f64)>, this| match best {
            Some(b) if b.2 >= this.2 => Some(b),
            _ => Some(this),
        })
}

/// `serving/a-distribution-out-of-order`, and the shares and turns of the
/// load (`serving/a-quantity-that-does-not-read`).
fn load_figures(cat: &Catalogue, node: &Node, diags: &mut Diagnostics) {
    let vocabulary = quantities(cat.schema);
    let all = shapes(node);
    for (i, _) in all.iter().enumerate() {
        for side in ["in", "out"] {
            for q in &vocabulary {
                let base = format!("expects.requests.{i}.{side}.{q}");
                let Some(dist) = at(node, &base) else { continue };
                let read: Vec<(&str, String, f64)> = ORDER
                    .iter()
                    .filter_map(|which| {
                        let written = dist.get(which).and_then(text_of)?;
                        match amount(q, &written) {
                            Ok(Amount::Number(n)) => Some((*which, written, n)),
                            _ => None,
                        }
                    })
                    .collect();
                for pair in read.windows(2) {
                    let ((low, lw, l), (high, hw, h)) = (&pair[0], &pair[1]);
                    if l <= h {
                        continue;
                    }
                    let path = format!("{base}.{high}");
                    diags.push(Diagnostic::error(
                        "serving/a-distribution-out-of-order",
                        span_of(node, &path).unwrap_or_else(|| node.span.clone()),
                        format!(
                            "'{q}' gives `{low}: {lw}` and `{high}: {hw}`, and a {high} is never \
                             below the {low}: the figures of a size are at-least ≤ typical ≤ p95 \
                             ≤ at-most, so these cannot all be true."
                        ),
                        format!("Make `{high}` at least {lw}, or `{low}` at most {hw}."),
                    ));
                    break;
                }
            }
        }
    }
    // The pace a stream of sound is kept at.
    if let Some(line) = at(node, "promises.keeps-pace")
        && let Some(written) = text_of(line)
        && let Err(why) = pace(&written)
    {
        diags.push(Diagnostic::error(
            "serving/a-pace-slower-than-real-time",
            span_of(node, "promises.keeps-pace").unwrap_or_else(|| line.span.clone()),
            format!("`keeps-pace: {written}` does not hold: {why}."),
            "Promise a pace of at least real time — `keeps-pace: 1.2` — or take the line out."
                .to_string(),
        ));
    }
    // Shares: each a fraction, and together the whole load.
    let mut total = 0.0;
    let mut every = !all.is_empty();
    for (i, shape) in all.iter().enumerate() {
        let Some(line) = shape.get("share") else {
            every = false;
            continue;
        };
        let Some(share) = text_of(line).and_then(|t| t.parse::<f64>().ok()) else {
            every = false;
            continue; // not a number: the schema's refusal
        };
        if !(share > 0.0 && share <= 1.0) {
            diags.push(Diagnostic::error(
                "serving/a-quantity-that-does-not-read",
                span_of(node, &format!("expects.requests.{i}.share")).unwrap_or_else(|| line.span.clone()),
                format!(
                    "`share: {share}` does not read: a share of requests is a fraction above \
                     nothing and at most all of them."
                ),
                "Write the fraction of requests that have this shape — `share: 0.3`.".to_string(),
            ));
            every = false;
        }
        total += share;
    }
    if every && (total - 1.0).abs() > 1e-6 {
        let line = at(node, "expects.requests").map_or_else(|| node.span.clone(), |n| {
            span_of(node, "expects.requests").unwrap_or_else(|| n.span.clone())
        });
        diags.push(Diagnostic::error(
            "serving/a-quantity-that-does-not-read",
            line,
            format!(
                "The shares of the request shapes add up to {}, and together they are every \
                 request: they add up to 1.",
                (total * 1e6).round() / 1e6
            ),
            "Make the `share:` of the shapes add up to 1 — a single shape is `share: 1`."
                .to_string(),
        ));
    }
    // Turns: how many requests one session makes.
    if let Some(line) = at(node, "expects.turns.per-session")
        && let Some(written) = text_of(line)
        && !reads_as_turns(&written)
    {
        diags.push(Diagnostic::error(
            "serving/a-quantity-that-does-not-read",
            span_of(node, "expects.turns.per-session").unwrap_or_else(|| line.span.clone()),
            format!(
                "`per-session: {written}` does not read: it is how many requests one session \
                 makes, a number above nothing, or a spread of two such numbers."
            ),
            "Write a count — `per-session: \"5\"` — or a spread — `per-session: \"2-6\"`."
                .to_string(),
        ));
    }
}

/// A count of turns above nothing, or a spread `low-high` of two.
fn reads_as_turns(written: &str) -> bool {
    let count = |t: &str| t.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0);
    match written.split_once('-') {
        Some((low, high)) if !low.trim().is_empty() => {
            matches!((count(low), count(high)), (Some(l), Some(h)) if l <= h)
        }
        _ => count(written).is_some(),
    }
}

/// The request shapes of the load (`expects.requests`).
fn shapes(node: &Node) -> &[Node] {
    at(node, "expects.requests").and_then(Node::as_list).unwrap_or_default()
}

// ─────────────────────────────────────────────────────────── what the reached work is

/// One reached work, on one engine that runs it.
struct Done<'a> {
    work: String,
    engine: String,
    token: Token<'a>,
}

/// Every work the route reaches, with the engine token of each pool that runs
/// it. `None` when the route reaches nothing that can be said, or some reached
/// work's engine token cannot be found: then nothing here is decided.
fn reached_work<'a>(cat: &Catalogue<'a>, node: &Node, graph: &Graph) -> Option<Vec<Done<'a>>> {
    let reached = graph.reachable()?;
    let mut done = Vec::new();
    for work in &reached {
        let kind = at(node, &format!("work.{work}.kind")).and_then(text_of)?;
        for pool in pools_running(node, work) {
            let pool = at(node, &format!("pools.{pool}"))?;
            let engine = pool.get("engine").and_then(text_of)?;
            match lookup_under(cat, &Key::of_pool(pool), "work-kinds", &kind) {
                Lookup::Listed(token) => done.push(Done {
                    work: work.clone(),
                    engine,
                    token,
                }),
                Lookup::NotListed | Lookup::NoRecord => return None,
            }
        }
    }
    Some(done)
}

/// A decision on `done`, made on the firmest of their records.
fn basis_of(done: &[&Done]) -> Basis {
    if !done.is_empty() && done.iter().all(|d| d.token.basis == Basis::Baseline) {
        Basis::Baseline
    } else {
        Basis::Exact
    }
}

// ─────────────────────────────────────────────────────────── the unit the work is counted in

/// `serving/work-counted-in-another-unit` (docs/101 §4.2).
fn counted_otherwise(node: &Node, done: &[Done], diags: &mut Diagnostics) {
    let mut told: BTreeSet<&str> = BTreeSet::new();
    for d in done {
        let written = at(node, &format!("work.{}", d.work)).and_then(|w| w.get("counted-in"));
        let (Some(line), Some(says), Some(counts)) =
            (written, written.and_then(text_of), d.token.node.get("counted-in").and_then(text_of))
        else {
            continue;
        };
        if says == counts || !told.insert(&d.work) {
            continue;
        }
        diags.push(decide_on(
            basis_of(&[d]),
            Diagnostic::error(
                "serving/work-counted-in-another-unit",
                line.span.clone(),
                format!(
                    "'{}' is counted in {says} here, and '{}' counts that kind of work in {counts}, \
                     so a figure per one of the two would be read as a figure per one of the other.",
                    d.work, d.engine
                ),
                format!("Write `counted-in: {counts}`, or leave it out: the engine's record says it."),
            ),
        ));
    }
}

// ─────────────────────────────────────────────────────────── the load sizes the work

/// `serving/a-load-that-does-not-say-what-sizes-it` (docs/101 §4.12b).
fn unsized_load(cat: &Catalogue, node: &Node, done: &[Done], diags: &mut Diagnostics) {
    let Some(expects) = node.get("expects") else {
        return; // a deployment that says no load is not sized, and not refused
    };
    let said: BTreeSet<String> = shapes(node)
        .iter()
        .flat_map(|s| ["in", "out"].map(|side| s.get(side).and_then(Node::as_map)))
        .flatten()
        .flat_map(|m| m.keys().cloned())
        .collect();
    let vocabulary = quantities(cat.schema);
    let mut told: BTreeSet<String> = BTreeSet::new();
    for d in done {
        if told.contains(&d.work) {
            continue;
        }
        let missing: Vec<String> = words(d.token.node.get("sized-by"))
            .into_iter()
            .filter(|q| vocabulary.contains(q) && !said.contains(q))
            .collect();
        if missing.is_empty() {
            continue;
        }
        told.insert(d.work.clone());
        let named: Vec<String> = missing.iter().map(|q| format!("'{q}'")).collect();
        diags.push(decide_on(
            basis_of(&[d]),
            Diagnostic::error(
                "serving/a-load-that-does-not-say-what-sizes-it",
                span_of(node, "expects.requests")
                    .or_else(|| span_of(node, "expects"))
                    .unwrap_or_else(|| expects.span.clone()),
                format!(
                    "'{}' on '{}' takes as long as its {} say, and no request shape under \
                     `expects:` says how much of {} a request carries, so nothing can size it.",
                    d.work,
                    d.engine,
                    words(d.token.node.get("sized-by"))
                        .iter()
                        .map(|q| format!("'{q}'"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    named.join(" or ")
                ),
                format!(
                    "Add {} under `in:` or `out:` of a request shape in `expects.requests` — \
                     `{}: {{typical: 4, at-most: 8}}`.",
                    named.join(", "),
                    missing[0]
                ),
            ),
        ));
    }
}

/// `serving/more-per-call-than-the-engine-takes` (docs/101 §4.12b).
fn too_much_per_call(cat: &Catalogue, node: &Node, done: &[Done], diags: &mut Diagnostics) {
    let vocabulary = quantities(cat.schema);
    let mut told: BTreeSet<String> = BTreeSet::new();
    for d in done {
        let Some(limits) = d.token.node.get("per-call-at-most") else {
            continue;
        };
        for q in &vocabulary {
            // A limit below one is the schema's refusal (`quantity-counts`).
            let Some(limit) = limits
                .get(q)
                .and_then(text_of)
                .and_then(|t| t.parse::<f64>().ok())
                .filter(|l| *l >= 1.0)
            else {
                continue;
            };
            let split = at(node, &format!("route.splits.{q}"))
                .and_then(text_of)
                .and_then(|t| t.parse::<f64>().ok());
            if split.is_some_and(|s| s <= limit) {
                continue;
            }
            for (i, _) in shapes(node).iter().enumerate() {
                for side in ["in", "out"] {
                    let base = format!("expects.requests.{i}.{side}.{q}");
                    // The largest figure the size gives; one that does not
                    // read is said once, above, and a picture has no count.
                    let Some((which, written, carried)) =
                        at(node, &base).and_then(|dist| largest(dist, q))
                    else {
                        continue;
                    };
                    if carried <= limit || !told.insert(format!("{base}.{which}")) {
                        continue;
                    }
                    let path = format!("{base}.{which}");
                    let splits = match split {
                        Some(s) => format!(" `route.splits` splits it into calls of {s}, which is still more."),
                        None => String::new(),
                    };
                    diags.push(decide_on(
                        basis_of(&[d]),
                        Diagnostic::error(
                            "serving/more-per-call-than-the-engine-takes",
                            span_of(node, &path).unwrap_or_else(|| node.span.clone()),
                            format!(
                                "A request of this shape carries {written} '{q}' (its `{which}`), and \
                                 '{}' takes at most {limit} in one call of '{}', so a call this \
                                 large is turned away.{splits}",
                                d.engine, d.work
                            ),
                            match split {
                                Some(_) => format!(
                                    "Make `route.splits.{q}` at most {limit}, so each call is one \
                                     the engine takes, or bring `{which}` down to {limit}."
                                ),
                                None => format!(
                                    "Add `splits: {{{q}: {limit}}}` under `route`, so a larger \
                                     request is split into calls the engine takes, or bring \
                                     `{which}` down to {limit}."
                                ),
                            },
                        ),
                    ));
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────── promises

/// What the caller hears of one reached work while it works: its token's
/// `streams:`, unless every step out of it sends back only the final result
/// or nothing (`returns: final` or `none`) and it is not the work that
/// answers.
fn heard(work: &str, graph: &Graph, answers_from: Option<&str>, streams: String) -> String {
    let returns: Vec<String> = graph.out_of(work).filter_map(|s| s.returns()).collect();
    if returns.iter().any(|r| r == "stream") || answers_from == Some(work) {
        return streams;
    }
    let out = graph.out_of(work).count();
    let quiet = returns
        .iter()
        .filter(|r| matches!(r.as_str(), "final" | "none"))
        .count();
    if out > 0 && quiet == out {
        "nothing".to_string()
    } else {
        streams
    }
}

/// `serving/a-promise-this-work-cannot-be-measured-by` (docs/101 §4.12d).
fn unmeasurable(node: &Node, graph: &Graph, done: &[Done], diags: &mut Diagnostics) {
    let Some(promises) = node.get("promises") else {
        return;
    };
    if done.is_empty() {
        return;
    }
    let answers_from = graph.route.get("answers-from").and_then(text_of);
    let streaming: Vec<(&Done, String)> = done
        .iter()
        .map(|d| {
            let streams = d.token.node.get("streams").and_then(text_of).unwrap_or_else(|| "nothing".into());
            (d, heard(&d.work, graph, answers_from.as_deref(), streams))
        })
        .collect();
    let all: Vec<&Done> = done.iter().collect();
    let basis = basis_of(&all);
    let promise_span = |field: &str, line: &Node| span_of(node, &format!("promises.{field}")).unwrap_or_else(|| line.span.clone());
    let what_streams = || -> String {
        let said: Vec<String> = streaming
            .iter()
            .map(|(d, s)| format!("'{}' streams {s}", d.work))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        said.join(", ")
    };

    if let Some(line) = promises.get("per-word-under")
        && !streaming.iter().any(|(_, s)| s == "tokens")
    {
        diags.push(decide_on(
            basis,
            Diagnostic::error(
                "serving/a-promise-this-work-cannot-be-measured-by",
                promise_span("per-word-under", line),
                format!(
                    "`per-word-under` is the time between one streamed token and the next, and \
                     no work the caller hears streams tokens ({}), so there is no gap to measure.",
                    what_streams()
                ),
                "Take `per-word-under` out, and promise `finishes-within` (the whole answer) or \
                 `first-reply-within` instead."
                    .to_string(),
            ),
        ));
    }

    if let Some(line) = promises.get("keeps-pace") {
        let audio = streaming.iter().any(|(_, s)| s == "audio")
            || done
                .iter()
                .any(|d| words(d.token.node.get("sized-by")).iter().any(|q| q == "audio-seconds"));
        if !audio {
            diags.push(decide_on(
                basis,
                Diagnostic::error(
                    "serving/a-promise-this-work-cannot-be-measured-by",
                    promise_span("keeps-pace", line),
                    format!(
                        "`keeps-pace` is how much faster than real time sound is handled, and no \
                         work here streams sound or is sized by 'audio-seconds' ({}), so there is \
                         no pace to keep.",
                        what_streams()
                    ),
                    "Take `keeps-pace` out, and promise `finishes-within` or a `rate-at-least` \
                     instead."
                        .to_string(),
                ),
            ));
        }
    }

    if let Some(line) = promises.get("first-reply-within")
        && streaming.iter().all(|(_, s)| s == "nothing")
    {
        diags.push(decide_on(
            basis,
            Diagnostic::note(
                "serving/a-promise-this-work-cannot-be-measured-by",
                promise_span("first-reply-within", line),
                "Nothing the caller hears is streamed here, so `first-reply-within` measures the \
                 whole answer, the same as `finishes-within`.",
                "Nothing to change if that is meant; otherwise promise `finishes-within` and take \
                 `first-reply-within` out.",
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = include_str!("../../../../spec/serving-fit.yaml");

    fn section(name: &str) -> Vec<Node> {
        let table = pact_doc::parse_yaml(TABLE, camino::Utf8Path::new("spec/serving-fit.yaml")).unwrap();
        table.get(name).and_then(Node::as_list).unwrap().to_vec()
    }

    fn text(row: &Node, key: &str) -> Option<String> {
        row.get(key).and_then(text_of)
    }

    #[test]
    fn every_quantity_in_the_shared_table_reads_as_it_says() {
        let rows = section("quantities");
        assert!(rows.len() >= 10);
        for row in rows {
            let (q, written) = (text(&row, "quantity").unwrap(), text(&row, "written").unwrap());
            let got = amount(&q, &written);
            match (row.get("reads"), text(&row, "because")) {
                (Some(reads), None) => {
                    let want = match reads.as_list() {
                        Some([w, h]) => Amount::Picture {
                            width: text_of(w).unwrap().parse().unwrap(),
                            height: text_of(h).unwrap().parse().unwrap(),
                        },
                        _ => Amount::Number(text_of(reads).unwrap().parse().unwrap()),
                    };
                    assert_eq!(got, Ok(want), "{q}: {written}");
                }
                (None, Some(because)) => assert_eq!(got, Err(because), "{q}: {written}"),
                _ => panic!("a row says `reads:` or `because:`, not both: {q}: {written}"),
            }
        }
    }

    #[test]
    fn every_rate_in_the_shared_table_reads_as_it_says() {
        let rows = section("rates");
        assert!(rows.len() >= 8);
        for row in rows {
            let written = text(&row, "written").unwrap();
            let got = rate(&written);
            match (row.get("reads"), text(&row, "because")) {
                (Some(reads), None) => {
                    let per = match text(reads, "per").unwrap().as_str() {
                        "second" => Per::Second,
                        "minute" => Per::Minute,
                        "hour" => Per::Hour,
                        other => panic!("{other}"),
                    };
                    let want = Rate {
                        count: text(reads, "count").unwrap().parse().unwrap(),
                        per,
                        per_stream: text(reads, "per-stream").as_deref() == Some("yes"),
                    };
                    assert_eq!(got, Ok(want), "{written}");
                }
                (None, Some(because)) => assert_eq!(got, Err(because), "{written}"),
                _ => panic!("a row says `reads:` or `because:`, not both: {written}"),
            }
        }
        assert!((rate("20 per minute").unwrap().per_second() - 20.0 / 60.0).abs() < 1e-12);
    }

    #[test]
    fn a_work_that_sends_back_only_its_final_result_streams_nothing_to_the_caller() {
        let d = pact_doc::parse_yaml(
            "work: {a: {kind: x}, b: {kind: x}, c: {kind: x}}\n\
             route:\n  starts-at: a\n  answers-from: c\n  then:\n    - {from: a, to: b, returns: final}\n    - {from: b, to: c, returns: stream}\n",
            camino::Utf8Path::new("deployment.yaml"),
        )
        .unwrap();
        let g = Graph::of(&d).unwrap();
        assert_eq!(heard("a", &g, Some("c"), "tokens".into()), "nothing");
        assert_eq!(heard("b", &g, Some("c"), "tokens".into()), "tokens");
        assert_eq!(heard("c", &g, Some("c"), "audio".into()), "audio");
        assert_eq!(heard("a", &g, Some("a"), "tokens".into()), "tokens", "the answer is heard");
    }

    #[test]
    fn every_pace_in_the_shared_table_reads_as_it_says() {
        let rows = section("pace");
        assert!(rows.len() >= 4);
        for row in rows {
            let written = text(&row, "written").unwrap();
            match (row.get("reads"), text(&row, "because")) {
                (Some(reads), None) => {
                    assert_eq!(pace(&written), Ok(text_of(reads).unwrap().parse().unwrap()));
                }
                (None, Some(because)) => assert_eq!(pace(&written), Err(because), "{written}"),
                _ => panic!("a row says `reads:` or `because:`: {written}"),
            }
        }
    }

    #[test]
    fn admission_reads_the_shared_table() {
        let rows = section("admission");
        assert!(rows.len() >= 6);
        for row in rows {
            if let Some(grows) = text(&row, "grows") {
                let grows = match grows.as_str() {
                    "yes" => Some(true),
                    "no" => Some(false),
                    _ => None,
                };
                let want = text(&row, "needs-line").as_deref() == Some("yes");
                assert_eq!(needs_a_memory_line(grows), want, "grows {grows:?}");
                continue;
            }
            let written = text(&row, "written").unwrap();
            match (row.get("reads"), text(&row, "because")) {
                (Some(reads), None) => {
                    assert_eq!(memory_line(&written), Ok(text_of(reads).unwrap().parse().unwrap()));
                }
                (None, Some(because)) => assert_eq!(memory_line(&written), Err(because), "{written}"),
                _ => panic!("a row says `reads:` or `because:`: {written}"),
            }
        }
    }
}
