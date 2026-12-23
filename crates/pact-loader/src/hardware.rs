//! **What a model needs of the machine that runs it**: a catalogue row's
//! `size:` (how many parameters) and `requires: {memory, accelerator}`.
//!
//! A runtime that knows its machine leaves out a model served on that machine
//! alone when the machine cannot hold it (`pact_adapters.machine.fits`). So a
//! figure written here has to read the same way in every runtime, and one that
//! does not read is refused where it is written rather than skipped where it is
//! used — a skipped memory figure would bind a model the machine cannot load.
//! `spec/hardware-fit.yaml` holds the readings; this reads its value sections.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-parameter-count-that-does-not-read` | a workspace row's `size.value` is not a count such as `7.6B`, `500M` or `8000000000`, nor `unknown` |
//! | `loader/a-memory-figure-that-does-not-read` | a workspace row's `requires.memory.value` is not an amount such as `4.7 GB` or `9 GiB`, nor `unknown`; on a host's catalogue, also a device class's `memory` or `host-memory`, an engine's `memory.terms.<t>.amount`, or a kept tier's `holds` |
//! | `loader/a-unit-that-cannot-hold-its-model` | on a host's catalogue, a pool's memory terms add up to more than its unit holds: `devices × memory × device-fraction` (× its share of a device) for the terms on the device, `pods × host-memory` for those on the machine (docs/101 §4.11b, §4.12e; docs/102 §6.7). A term written `unknown` leaves the fit undecided, which is reported, never refused |
//!
//! **The memory budget is a fixed sum, never authored** (docs/101 §4.11b).
//! `spec/hardware-fit.yaml`'s `budget:` names its terms, their order and
//! their rounding; its `units:` rows pin the decision. For one pool on one
//! device class, the sum is:
//!
//! 1. the weights: for each model the pool loads, its `size` — or, where the
//!    work the pool runs `uses-part`, each such part's `size` — times the
//!    bits of the number format it is held in (`precision.weights`, else the
//!    row's `checkpoint-precision`, as the engine's `precisions:` token gives
//!    its `bits`), divided by eight;
//! 2. each of the engine record's `memory.terms` that gives an `amount`,
//!    counted once per unit, per device or per part held (`per:`), on the
//!    device or on the machine (`lives-on:`). An engine that lists no `kv`
//!    term has none summed;
//! 3. the `holds` of each device tier of the deployment's keeps that the pool
//!    holds (its `home`, or any pool whose engine keeps that kind), and of
//!    each host tier, held to the machine's memory;
//! 4. for state that grows with the requests in flight, room for one: where
//!    the engine says what a token of a kind takes (`keeps.<kind>.per-token`)
//!    and neither 2 nor 3 sets memory aside for that kind, the longest request
//!    the deployment expects (`expects.requests`, the text tokens in and out)
//!    times that amount, on the device. A pool that cannot hold one cannot
//!    serve it, however few it admits.
//!
//! A device class of `kind: cpu` has no device memory of its own: every term
//! is held to its machines' memory.

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::{Node, Value};

use crate::serving::capability::{self, Lookup};
use crate::serving::fit::{self, Ask, Proportion};
use crate::serving::{Basis, Catalogue, Merged, at, decide_on, span_of, text_of, words};

/// The rule a unit whose memory terms overflow it is refused under.
pub const UNIT_FIT: &str = "loader/a-unit-that-cannot-hold-its-model";
const MEMORY_FIGURE: &str = "loader/a-memory-figure-that-does-not-read";

/// `size.value` as a number of parameters: a number and an optional `K`, `M`,
/// `B` or `T` (either case), above zero, exactly as written: `56.5832K` is
/// 56583.2, which no double holds. `None` when it does not read.
pub fn parameters(text: &str) -> Option<Proportion> {
    let text = text.trim();
    let (number, scale) = match text.chars().last()? {
        'k' | 'K' => (&text[..text.len() - 1], 1_000),
        'm' | 'M' => (&text[..text.len() - 1], 1_000_000),
        'b' | 'B' => (&text[..text.len() - 1], 1_000_000_000),
        't' | 'T' => (&text[..text.len() - 1], 1_000_000_000_000),
        _ => (text, 1),
    };
    let count = decimal(number.trim_end())?.times(scale);
    (!count.is_zero()).then_some(count)
}

/// `requires.memory.value` in bytes: a number, an optional space, and `KB`,
/// `MB`, `GB`, `TB` or `KiB`, `MiB`, `GiB`, `TiB`, above zero, to the nearest
/// whole byte, a half going up. A bare number is refused — bytes and
/// gigabytes differ by a factor nobody should guess.
pub fn bytes(text: &str) -> Option<u64> {
    let text = text.trim();
    let (number, unit) = text.split_at(text.find(|c: char| c.is_ascii_alphabetic())?);
    let scale: u64 = match unit {
        "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        "KiB" => 1 << 10,
        "MiB" => 1 << 20,
        "GiB" => 1 << 30,
        "TiB" => 1 << 40,
        _ => return None,
    };
    let amount = decimal(number.trim_end())?.nearest_times(scale, 1);
    (amount > 0).then_some(amount)
}

/// Digits with an optional fraction (`7`, `7.6`), exactly; no sign, exponent
/// or spaces inside — the same reading the Python and TypeScript ports take.
fn decimal(text: &str) -> Option<Proportion> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(whole) && digits(fraction)).then(|| Proportion::read(whole, fraction))
}

/// Refuse a workspace row's `size:` or `requires.memory:` figure that does not
/// read. The distribution's rows are held to the same reading by a test.
pub fn check(document: &Node, diags: &mut Diagnostics) {
    let Some(rows) = document
        .get("models")
        .and_then(|c| c.get("models"))
        .and_then(Node::as_map)
    else {
        return;
    };
    for (model, row) in rows {
        figures(model, &row.node, diags);
    }
}

/// The same refusal on a host's catalogue (docs/101 §2), whose rows sit at the
/// top of the document rather than under a workspace's `models:`. Every part of
/// a row (`parts:`, docs/101 §4.12f) is held to the same two readings.
pub fn check_catalogue(catalogue: &Node, diags: &mut Diagnostics) {
    let Some(rows) = catalogue.get("models").and_then(Node::as_map) else {
        return;
    };
    for (model, row) in rows {
        figures(model, &row.node, diags);
        if let Some(parts) = row.node.get("parts").and_then(Node::as_map) {
            for (part, entry) in parts {
                figures(&format!("{model}.parts.{part}"), &entry.node, diags);
            }
        }
    }
    readings(catalogue, diags);
}

/// Every other amount of memory a host's catalogue writes, read the way a
/// row's `requires.memory` is, so the budget never sums a figure that does
/// not read: a device class's `memory` and `host-memory`, an engine's memory
/// terms, and the tiers of every deployment's keeps.
fn readings(catalogue: &Node, diags: &mut Diagnostics) {
    let each = |section: &str| -> Vec<(String, &Node)> {
        catalogue
            .get(section)
            .and_then(Node::as_map)
            .map(|m| m.iter().map(|(k, e)| (k.clone(), &e.node)).collect())
            .unwrap_or_default()
    };
    let mut amounts: Vec<(String, &Node)> = Vec::new();
    for (name, cluster) in each("clusters") {
        for (class, entry) in cluster
            .get("devices")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            for key in ["memory", "host-memory"] {
                if let Some(v) = entry.node.get(key) {
                    amounts.push((
                        format!("cluster '{name}', device class '{class}', '{key}'"),
                        v,
                    ));
                }
            }
        }
    }
    for (name, engine) in each("engines") {
        let terms = engine
            .get("memory")
            .and_then(|m| m.get("terms"))
            .and_then(Node::as_map);
        for (term, entry) in terms.into_iter().flatten() {
            if let Some(v) = entry.node.get("amount") {
                amounts.push((format!("engine '{name}', memory term '{term}'"), v));
            }
        }
    }
    for (name, deployment) in each("deployments") {
        let keeps = deployment.get("keeps").and_then(Node::as_map);
        for (keep, entry) in keeps.into_iter().flatten() {
            let tiers = entry.node.get("tiers").and_then(Node::as_map);
            for (tier, t) in tiers.into_iter().flatten() {
                if let Some(v) = t.node.get("holds") {
                    amounts.push((
                        format!("deployment '{name}', keep '{keep}', tier '{tier}'"),
                        v,
                    ));
                }
            }
        }
    }
    for (whose, value) in amounts {
        let Some(text) = text_of(value) else {
            continue;
        };
        if text != "unknown" && bytes(&text).is_none() {
            diags.push(Diagnostic::error(
                MEMORY_FIGURE,
                value.span.clone(),
                format!("The {whose} is `{text}`, which is not an amount of memory."),
                "Write it with its unit, like `80 GB`, `2 GiB` or `512 MiB`, or `unknown`."
                    .to_string(),
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// The memory budget of one unit (docs/101 §4.11b, §4.12e; docs/102 §6.7)
// ---------------------------------------------------------------------------

/// One term of a unit's memory budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// What it is, as the refusal prints it: `weights of 'chat-model-a' (7B at
    /// 16 bits)`, `'kv' (2 × 40 GB, per device)`.
    pub what: String,
    /// How much; `None` for a term written `unknown`.
    pub bytes: Option<u64>,
    /// Whether it is held in the machine's memory rather than the device's.
    pub on_host: bool,
}

/// What one member of a pool has to hold its terms in, on one device class.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    /// Machines one member spans.
    pub pods: u64,
    /// Devices one member uses, over all its machines.
    pub devices: u64,
    /// One device's memory, where the class says it.
    pub memory: Option<u64>,
    /// One machine's memory, where the class says it.
    pub host_memory: Option<u64>,
    /// `memory.device-fraction`; one when not written.
    pub fraction: f64,
    /// The share of a device each member takes; one when not written.
    pub share: f64,
    /// A class of `kind: cpu`, whose capacity is its machines' memory.
    pub cpu: bool,
}

impl Unit {
    /// What the device terms are held to: `devices × memory × fraction ×
    /// share`, rounded down to a whole byte. `None` for a class that does not
    /// say its memory, or has none of its own. The product is taken exactly:
    /// 0.57 of 100 GB is 57 GB, and in doubles it is a byte less. Only
    /// proportions written to more places than can be multiplied out are
    /// taken in doubles.
    pub fn on_device(&self) -> Option<u64> {
        if self.cpu {
            return None;
        }
        let memory = self.memory?;
        let all = self.devices.saturating_mul(memory);
        let exact = Proportion::of(self.fraction).floor_times_both(Proportion::of(self.share), all);
        Some(exact.unwrap_or_else(|| (all as f64 * self.fraction * self.share).floor() as u64))
    }

    /// What the machine terms are held to: `pods × host-memory`. On a CPU
    /// class, with no host memory written, `devices × memory`.
    pub fn on_host(&self) -> Option<u64> {
        match (self.host_memory, self.cpu, self.memory) {
            (Some(host), _, _) => Some(self.pods.saturating_mul(host)),
            (None, true, Some(memory)) => Some(self.devices.saturating_mul(memory)),
            _ => None,
        }
    }
}

/// The decision on one side of a unit — its devices or its machines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fit {
    /// The terms fit.
    Holds { need: u64, have: u64 },
    /// The terms written add up to more than the side holds — unknown terms
    /// can only add to that.
    Over { need: u64, have: u64 },
    /// Every term written fits, and a term written `unknown` leaves it open.
    Unknown { known: u64, have: u64 },
}

/// The decision on each side of `unit` that has terms and a capacity:
/// `(on_host, fit)`, the devices first. A side whose capacity is not written
/// is not decided, as a machine figure that is left out decides nothing.
pub fn decide(unit: &Unit, terms: &[Term]) -> Vec<(bool, Fit)> {
    let mut out = Vec::new();
    for on_host in [false, true] {
        let side: Vec<&Term> = terms
            .iter()
            .filter(|t| unit.cpu || t.on_host == on_host)
            .collect();
        if unit.cpu && !on_host {
            continue;
        }
        if side.is_empty() {
            continue;
        }
        let have = if on_host {
            unit.on_host()
        } else {
            unit.on_device()
        };
        let Some(have) = have else {
            continue;
        };
        let need: u64 = side
            .iter()
            .filter_map(|t| t.bytes)
            .fold(0, u64::saturating_add);
        let unknown = side.iter().any(|t| t.bytes.is_none());
        out.push((
            on_host,
            if need > have {
                Fit::Over { need, have }
            } else if unknown {
                Fit::Unknown { known: need, have }
            } else {
                Fit::Holds { need, have }
            },
        ));
    }
    out
}

/// An amount as a refusal prints it: gigabytes to one decimal place,
/// `14 GB`, `2.1 GB` (`budget.rounding` in `spec/hardware-fit.yaml`).
pub fn shown(bytes: u64) -> String {
    let tenths = (bytes as f64 / 1e8).round() / 10.0;
    if tenths.fract() == 0.0 {
        format!("{} GB", tenths as u64)
    } else {
        format!("{tenths:.1} GB")
    }
}

/// The weights of `parameters` held at `bits` each, in whole bytes, rounded
/// to the nearest, a half going up (`budget.rounding`). Taken exactly: 56.5832K
/// parameters at 5 bits are 35364.5 bytes, and one half byte decides a unit
/// filled to its last.
pub fn weight_bytes(parameters: Proportion, bits: u64) -> u64 {
    parameters.nearest_times(bits, 8)
}

/// The sentence a unit that cannot hold its terms is refused with, every term
/// printed in `budget:` order.
pub fn over_message(
    pool: &str,
    class: &str,
    unit: &Unit,
    terms: &[Term],
    on_host: bool,
    need: u64,
    have: u64,
) -> String {
    let side: Vec<String> = terms
        .iter()
        .filter(|t| unit.cpu || t.on_host == on_host)
        .map(|t| match t.bytes {
            Some(b) => format!("{} {}", t.what, shown(b)),
            None => format!("{} unknown", t.what),
        })
        .collect();
    let capacity = if on_host {
        match unit.host_memory {
            Some(host) => format!(
                "{} machine{} × {}",
                unit.pods,
                if unit.pods == 1 { "" } else { "s" },
                shown(host)
            ),
            None => format!("{} × {}", unit.devices, shown(unit.memory.unwrap_or(0))),
        }
    } else {
        let mut c = format!(
            "{} device{} × {}",
            unit.devices,
            if unit.devices == 1 { "" } else { "s" },
            shown(unit.memory.unwrap_or(0))
        );
        if unit.fraction < 1.0 {
            c.push_str(&format!(" × {} of each", unit.fraction));
        }
        if unit.share < 1.0 {
            c.push_str(&format!(" × a share of {}", unit.share));
        }
        c
    };
    let place = if on_host {
        "the machine's memory"
    } else {
        "device memory"
    };
    format!(
        "Pool '{pool}' needs {} of {place} on '{class}' — {} — and one member has {}: {capacity}.",
        shown(need),
        side.join(" + "),
        shown(have)
    )
}

/// The parameters a size figure reads to: `Some(Some(n))` for a count,
/// `Some(None)` for `unknown`, `None` when nothing (or nothing readable) is
/// written.
fn size_of(holder: &Node) -> Option<Option<Proportion>> {
    let text = text_of(holder.get("size")?.get("value")?)?;
    if text == "unknown" {
        return Some(None);
    }
    parameters(&text).map(Some)
}

/// The bits of `precision` as the engine lists it.
fn bits_of(cat: &Catalogue, engine: &str, precision: &str) -> Option<u64> {
    match capability::lookup(cat, engine, "precisions", precision) {
        Lookup::Listed(token) => match token.node.get("bits").map(|n| &n.value) {
            Some(Value::Int(b)) if *b >= 1 => Some(*b as u64),
            _ => None,
        },
        Lookup::NotListed | Lookup::NoRecord => None,
    }
}

/// The terms one pool holds, in `budget:` order, and how many parts it holds.
fn terms_of(
    cat: &Catalogue,
    deployment: &Node,
    pool_name: &str,
    pool: &Node,
    devices: u64,
) -> Vec<Term> {
    let engine = pool.get("engine").and_then(text_of).unwrap_or_default();
    let models = words(pool.get("models"));
    let works = deployment.get("work");
    // 1. weights: the parts the pool's work uses, else each whole model.
    let mut parts: Vec<(String, String)> = Vec::new();
    for work in words(pool.get("runs")) {
        let Some(w) = works.and_then(|m| m.get(&work)) else {
            continue;
        };
        let Some(part) = w.get("uses-part").and_then(text_of) else {
            continue;
        };
        let model = w
            .get("model")
            .and_then(text_of)
            .or_else(|| (models.len() == 1).then(|| models[0].clone()));
        if let Some(model) = model
            && !parts.contains(&(model.clone(), part.clone()))
        {
            parts.push((model, part));
        }
    }
    let mut terms = Vec::new();
    let mut held_models: Vec<String> = models.clone();
    for (model, _) in &parts {
        if !held_models.contains(model) {
            held_models.push(model.clone());
        }
    }
    for model in &held_models {
        let Some(row) = cat.model(model) else {
            continue;
        };
        let precision = pool
            .get("precision")
            .and_then(|p| p.get("weights"))
            .and_then(text_of)
            .or_else(|| row.get("checkpoint-precision").and_then(text_of));
        let bits = precision.and_then(|p| bits_of(cat, &engine, &p));
        let mine: Vec<&String> = parts
            .iter()
            .filter(|(m, _)| m == model)
            .map(|(_, p)| p)
            .collect();
        // The row's own memory figure (`requires.memory`), read when the
        // whole model is held: the larger of it and the weights counted
        // from `size:` stands, and with no size (or no number format to
        // count it at) it stands alone. Unknown when it says `unknown`.
        let required = at(row, "requires.memory.value").and_then(text_of);
        if mine.is_empty() {
            let counted = match (size_of(row), bits) {
                (Some(Some(n)), Some(bits)) => Some((weight_bytes(n, bits), size_text(row), bits)),
                _ => None,
            };
            let needs = required.as_deref().map(|r| (r == "unknown", bytes(r), r.to_string()));
            match (counted, needs) {
                (Some((w, written, bits)), Some((false, Some(r), said))) if r > w => {
                    terms.push(Term {
                        what: format!(
                            "weights of '{model}' ({said}, its row's `requires.memory`, more than \
                             {written} at {bits} bits)"
                        ),
                        bytes: Some(r),
                        on_host: false,
                    });
                }
                (Some((w, written, bits)), _) => terms.push(Term {
                    what: format!("weights of '{model}' ({written} at {bits} bits)"),
                    bytes: Some(w),
                    on_host: false,
                }),
                (None, Some((false, Some(r), said))) => terms.push(Term {
                    what: format!("weights of '{model}' ({said}, its row's `requires.memory`)"),
                    bytes: Some(r),
                    on_host: false,
                }),
                (None, Some((true, _, _))) => terms.push(Term {
                    what: format!("weights of '{model}' (memory unknown)"),
                    bytes: None,
                    on_host: false,
                }),
                (None, _) if matches!(size_of(row), Some(None)) => terms.push(Term {
                    what: format!("weights of '{model}' (size unknown)"),
                    bytes: None,
                    on_host: false,
                }),
                // Neither figure: the weights are not known, and the fit is
                // left open with a note rather than passed in silence.
                (None, None) if size_of(row).is_none() => terms.push(Term {
                    what: format!("weights of '{model}' (no `size:` or `requires.memory` on its row)"),
                    bytes: None,
                    on_host: false,
                }),
                (None, _) => {}
            }
            continue;
        }
        // A part is counted at its own number format: the pool's
        // `precision.parts.<part>`, then `precision.weights`, then the part's
        // `checkpoint-precision`, then the row's — the order the answer class
        // and the recompute fit read (`serving::answers`, `serving::route`).
        let pieces: Vec<(String, Option<Option<Proportion>>, String, u64)> = mine
            .iter()
            .filter_map(|part| {
                let node = row.get("parts").and_then(|p| p.get(part.as_str()));
                let format = at(pool, &format!("precision.parts.{part}"))
                    .and_then(text_of)
                    .or_else(|| at(pool, "precision.weights").and_then(text_of))
                    .or_else(|| node.and_then(|n| n.get("checkpoint-precision")).and_then(text_of))
                    .or_else(|| row.get("checkpoint-precision").and_then(text_of));
                let bits = format.and_then(|f| bits_of(cat, &engine, &f))?;
                Some((
                    format!("weights of part '{part}' of '{model}'"),
                    node.and_then(size_of),
                    node.map(size_text).unwrap_or_default(),
                    bits,
                ))
            })
            .collect();
        for (what, size, written, bits) in pieces {
            match size {
                Some(Some(n)) => terms.push(Term {
                    what: format!("{what} ({written} at {bits} bits)"),
                    bytes: Some(weight_bytes(n, bits)),
                    on_host: false,
                }),
                Some(None) => terms.push(Term {
                    what: format!("{what} (size unknown)"),
                    bytes: None,
                    on_host: false,
                }),
                None => {}
            }
        }
    }
    let held_parts = parts.len().max(1) as u64;
    // 2. the engine's own terms.
    let record_terms = cat
        .engine(&engine)
        .and_then(|e| e.get("memory"))
        .and_then(|m| m.get("terms"))
        .and_then(Node::as_map);
    for (name, entry) in record_terms.into_iter().flatten() {
        let term = &entry.node;
        let Some(amount) = term.get("amount").and_then(text_of) else {
            continue;
        };
        let on_host = match term.get("lives-on").and_then(text_of).as_deref() {
            Some("host") => true,
            Some("device") | Some(_) | None => false,
        };
        let (times, per) = match term.get("per").and_then(text_of).as_deref() {
            Some("device") => (devices, "per device"),
            Some("part") => (held_parts, "per part"),
            Some("unit") | Some(_) | None => (1, "per unit"),
        };
        let counted = if amount == "unknown" {
            None
        } else {
            match bytes(&amount) {
                Some(b) => Some(b.saturating_mul(times)),
                None => continue, // refused where it is written
            }
        };
        let what = if times == 1 {
            format!("'{name}'")
        } else {
            format!("'{name}' ({times} × {amount}, {per})")
        };
        terms.push(Term {
            what,
            bytes: counted,
            on_host,
        });
    }
    // Kinds of state memory is set aside for already.
    let mut set_aside: Vec<String> = record_terms.into_iter().flatten().map(|(name, _)| name.clone()).collect();
    // 3. the device tiers of what the deployment keeps on this pool.
    let keeps = deployment.get("keeps").and_then(Node::as_map);
    for (keep, entry) in keeps.into_iter().flatten() {
        let kept = &entry.node;
        let home = kept.get("home").and_then(text_of);
        let mine = match &home {
            Some(home) => home == pool_name,
            None => kept.get("kind").and_then(text_of).is_some_and(|kind| {
                matches!(
                    capability::lookup(cat, &engine, "keeps", &kind),
                    Lookup::Listed(_)
                )
            }),
        };
        if !mine {
            continue;
        }
        let tiers = kept.get("tiers").and_then(Node::as_map);
        for (tier, t) in tiers.into_iter().flatten() {
            // A tier on the device is held to device memory; one on the
            // machine's own memory to the machine's (`host-memory`).
            let on_host = match t.node.get("medium").and_then(text_of).as_deref() {
                Some("device") => false,
                Some("host") => true,
                Some(_) | None => continue,
            };
            let Some(holds) = t.node.get("holds").and_then(text_of) else {
                continue;
            };
            let counted = if holds == "unknown" {
                None
            } else {
                match bytes(&holds) {
                    Some(b) => Some(b),
                    None => continue,
                }
            };
            if !on_host {
                set_aside.extend(kept.get("kind").and_then(text_of));
            }
            terms.push(Term {
                what: format!("kept '{keep}' on its tier '{tier}'"),
                bytes: counted,
                on_host,
            });
        }
    }
    // 4. one request of the longest the deployment expects.
    if let Some(tokens) = longest_request(deployment) {
        let kinds = cat.engine(&engine).and_then(|e| e.get("keeps")).and_then(Node::as_map);
        for (kind, _) in kinds.into_iter().flatten().filter(|(k, _)| !set_aside.contains(k)) {
            let Lookup::Listed(token) = capability::lookup(cat, &engine, "keeps", kind) else {
                continue;
            };
            let Some((written, each)) = token.node.get("per-token").and_then(text_of).and_then(|t| Some((t.clone(), bytes(&t)?))) else {
                continue;
            };
            terms.push(Term {
                what: format!("'{kind}' of one request ({tokens} tokens × {written})"),
                bytes: Some(each.saturating_mul(tokens)),
                on_host: false,
            });
        }
    }
    terms
}

/// The text tokens of the longest request the deployment expects: what one
/// line of `expects.requests` reads and writes at most, the longest line.
fn longest_request(deployment: &Node) -> Option<u64> {
    let lines = at(deployment, "expects.requests").and_then(Node::as_list)?;
    let most = |line: &Node, side: &str| {
        let q = at(line, &format!("{side}.text-tokens"))?;
        let n = q.get("at-most").or_else(|| q.get("typical")).unwrap_or(q);
        text_of(n)?.parse::<u64>().ok()
    };
    lines.iter().map(|l| most(l, "in").unwrap_or(0) + most(l, "out").unwrap_or(0)).max().filter(|n| *n > 0)
}

fn size_text(holder: &Node) -> String {
    holder
        .get("size")
        .and_then(|s| s.get("value"))
        .and_then(text_of)
        .unwrap_or_default()
}

/// How one pool's terms fit on one device class it may run on.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassFit {
    /// The class, by its name in the cluster.
    pub class: String,
    /// What one member has on that class.
    pub unit: Unit,
    /// The decision on each side that has terms and a capacity:
    /// `(on_host, fit)`, the devices first ([`decide`]).
    pub verdicts: Vec<(bool, Fit)>,
}

impl ClassFit {
    /// The first side the terms do not fit, as `(on_host, need, have)`.
    pub fn over(&self) -> Option<(bool, u64, u64)> {
        self.verdicts.iter().find_map(|(on_host, f)| match f {
            Fit::Over { need, have } => Some((*on_host, *need, *have)),
            _ => None,
        })
    }

    /// The first side left open by a term written `unknown`, as
    /// `(on_host, known, have)`.
    pub fn unknown(&self) -> Option<(bool, u64, u64)> {
        self.verdicts.iter().find_map(|(on_host, f)| match f {
            Fit::Unknown { known, have } => Some((*on_host, *known, *have)),
            _ => None,
        })
    }
}

/// The whole decision on one pool's unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It fits where it may run.
    Fits,
    /// It does not: on every class it may run on one after another, or on
    /// any class it runs on at once (`mix`).
    Over,
    /// Nothing written is over, and a term written `unknown` leaves it open.
    Unknown,
    /// No class it may run on says enough to decide.
    Undecided,
}

/// One pool's memory budget against the classes it may run on: the terms, in
/// `budget:` order, and how they fit on each class.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitFit {
    pub pool: String,
    pub terms: Vec<Term>,
    /// Each class the pool may run on, once, in the order its device lines
    /// ask for them.
    pub classes: Vec<ClassFit>,
    /// Whether the pool runs members on several classes at once.
    pub mix: bool,
}

impl UnitFit {
    /// The decision `loader/a-unit-that-cannot-hold-its-model` makes.
    pub fn verdict(&self) -> Verdict {
        let decided = self.classes.iter().filter(|c| !c.verdicts.is_empty()).count();
        let over = self.classes.iter().filter(|c| c.over().is_some()).count();
        let refused = if self.mix {
            over > 0
        } else {
            decided > 0 && over == decided
        };
        if refused {
            Verdict::Over
        } else if self.classes.iter().any(|c| c.unknown().is_some()) {
            Verdict::Unknown
        } else if decided == 0 {
            Verdict::Undecided
        } else {
            Verdict::Fits
        }
    }
}

/// `memory.device-fraction` of a pool: one when not written; `None` when what
/// is written is not a share above nothing and at most all of it.
pub fn device_fraction(pool: &Node) -> Option<f64> {
    let fraction_node = pool.get("memory").and_then(|m| m.get("device-fraction"));
    let fraction = match fraction_node.map(|n| &n.value) {
        Some(Value::Int(i)) => *i as f64,
        Some(Value::Float(f)) => *f,
        _ => 1.0,
    };
    (fraction > 0.0 && fraction <= 1.0).then_some(fraction)
}

/// How pool `pool_name` of a merged deployment fits on the classes of the
/// deployment's cluster it may run on, with `extra_terms` added to the terms
/// it holds of its own — what another pool's work would add, for a receiver
/// that recomputes it (docs/102 §17.10).
///
/// `None` when the deployment names no such pool or no cluster the catalogue
/// has, when the pool is run outside, or when its device fraction does not
/// read (refused where it is written).
pub fn unit_fit(cat: &Catalogue, merged: &Merged, pool_name: &str, extra_terms: &[Term]) -> Option<UnitFit> {
    let cluster = merged
        .node
        .get("cluster")
        .and_then(text_of)
        .and_then(|c| cat.cluster(&c))?;
    let pool = fit::pools(&merged.node)
        .into_iter()
        .find(|(name, _)| *name == pool_name)
        .map(|(_, p)| p)?;
    fit_on(cat, &merged.node, cluster, pool_name, pool, extra_terms)
}

fn fit_on(
    cat: &Catalogue,
    deployment: &Node,
    cluster: &Node,
    pool_name: &str,
    pool: &Node,
    extra_terms: &[Term],
) -> Option<UnitFit> {
    let fraction = device_fraction(pool)?;
    let (pods, _) = fit::unit_size(pool);
    let devices = fit::unit_devices(pool);
    let mut terms = terms_of(cat, deployment, pool_name, pool, devices);
    terms.extend(extra_terms.iter().cloned());
    let mut classes: Vec<ClassFit> = Vec::new();
    for Ask { classes: answering, share, .. } in fit::asks(cluster, pool) {
        for (class_name, class) in answering {
            if classes.iter().any(|c| c.class == class_name) {
                continue;
            }
            let read = |key: &str| class.get(key).and_then(text_of).and_then(|t| bytes(&t));
            let unit = Unit {
                pods,
                devices,
                memory: read("memory"),
                host_memory: read("host-memory"),
                fraction,
                share: if share > 0.0 && share < 1.0 { share } else { 1.0 },
                cpu: class.get("kind").and_then(text_of).as_deref() == Some("cpu"),
            };
            let verdicts = decide(&unit, &terms);
            classes.push(ClassFit {
                class: class_name.to_string(),
                unit,
                verdicts,
            });
        }
    }
    Some(UnitFit {
        pool: pool_name.to_string(),
        terms,
        classes,
        mix: fit::is_mix(pool),
    })
}

/// `loader/a-unit-that-cannot-hold-its-model`, on every pool of one merged
/// deployment, against the classes of `cluster` each pool may run on.
///
/// A pool that may run on several classes one after another
/// (`first-that-fits`) is refused when none of them holds it; a pool that
/// runs on several at once (`mix`) when any does not.
pub fn check_units(
    cat: &Catalogue,
    deployment: &Merged,
    cluster: &Node,
    diags: &mut Diagnostics,
) {
    for (pool_name, pool) in fit::pools(&deployment.node) {
        let Some(fitted) = fit_on(cat, &deployment.node, cluster, pool_name, pool, &[]) else {
            let fraction = pool
                .get("memory")
                .and_then(|m| m.get("device-fraction"))
                .and_then(text_of)
                .unwrap_or_default();
            let span = pool
                .get("memory")
                .and_then(|m| span_of(m, "device-fraction"))
                .unwrap_or_else(|| pool.span.clone());
            diags.push(Diagnostic::error(
                UNIT_FIT,
                span,
                format!(
                    "Pool '{pool_name}' may fill {fraction} of each device's memory, and a \
                     share is more than nothing and at most all of it."
                ),
                "Write a fraction above 0 and at most 1 — `device-fraction: 0.9` — or leave \
                 it out for all of the device."
                    .to_string(),
            ));
            continue;
        };
        let terms = &fitted.terms;
        if terms.is_empty() {
            continue;
        }
        let engine = pool.get("engine").and_then(text_of).unwrap_or_default();
        let basis = cat.engine(&engine).map_or(Basis::Exact, Basis::of_record);
        let span = pool
            .get("unit")
            .map(|u| span_of(pool, "unit").unwrap_or_else(|| u.span.clone()))
            .unwrap_or_else(|| {
                span_of(&deployment.node, &format!("pools.{pool_name}"))
                    .unwrap_or_else(|| pool.span.clone())
            });
        match fitted.verdict() {
            Verdict::Over => {
                let over = fitted.classes.iter().filter_map(|c| c.over().map(|o| (c, o)));
                let shown_over: Vec<_> = if fitted.mix { over.collect() } else { over.take(1).collect() };
                for (class, (on_host, need, have)) in shown_over {
                    let fix = if on_host {
                        "Run it on machines with more memory, or keep less of it on the machine."
                    } else {
                        "Give each member more devices (`devices-per-pod:`) or larger ones, hold the \
                         weights in a narrower number format (`precision: {weights: fp8}`), or keep \
                         less on the device."
                    };
                    diags.push(decide_on(
                        basis,
                        Diagnostic::error(
                            UNIT_FIT,
                            span.clone(),
                            over_message(pool_name, &class.class, &class.unit, terms, on_host, need, have),
                            fix.to_string(),
                        ),
                    ));
                }
            }
            Verdict::Unknown => {
                let Some((class, (on_host, known, have))) =
                    fitted.classes.iter().find_map(|c| c.unknown().map(|u| (c, u)))
                else {
                    continue;
                };
                let open: Vec<&str> = terms
                    .iter()
                    .filter(|t| t.bytes.is_none())
                    .map(|t| t.what.as_str())
                    .collect();
                let place = if on_host {
                    "the machine's memory"
                } else {
                    "device memory"
                };
                diags.push(Diagnostic::note(
                    UNIT_FIT,
                    span,
                    format!(
                        "Whether pool '{pool_name}' fits on '{}' is not decided: {} {} \
                         `unknown`. The terms written come to {} of the {} of {place} one member has.",
                        class.class,
                        open.join(", "),
                        if open.len() == 1 { "is" } else { "are" },
                        shown(known),
                        shown(have)
                    ),
                    "Give each term an amount once it is measured — `amount: 2 GiB` on the \
                     engine's memory term, or the size on the model row."
                        .to_string(),
                ));
            }
            Verdict::Fits | Verdict::Undecided => {}
        }
    }
}

fn figures(model: &str, row: &Node, diags: &mut Diagnostics) {
    if let Some(value) = row.get("size").and_then(|f| f.get("value")) {
        let text = value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string());
        if text.trim() != "unknown" && parameters(&text).is_none() {
            diags.push(Diagnostic::error(
                "loader/a-parameter-count-that-does-not-read",
                value.span.clone(),
                format!(
                    "'{model}' gives its size as `{}`, which is not a count of parameters.",
                    text.trim()
                ),
                "Write it like `7.6B`, `405B`, `500M` or `8000000000`, or `unknown`.".to_string(),
            ));
        }
    }
    let memory = row
        .get("requires")
        .and_then(|r| r.get("memory"))
        .and_then(|f| f.get("value"));
    if let Some(value) = memory {
        let text = value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string());
        if text.trim() != "unknown" && bytes(&text).is_none() {
            diags.push(Diagnostic::error(
                "loader/a-memory-figure-that-does-not-read",
                value.span.clone(),
                format!(
                    "'{model}' says it needs `{}` of memory, which is not an amount of memory a \
                     runtime can hold a machine to.",
                    text.trim()
                ),
                "Write it with its unit, like `4.7 GB`, `9 GiB` or `800 MB`, or `unknown`."
                    .to_string(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VECTORS: &str = include_str!("../../../spec/hardware-fit.yaml");
    const SHIPPED: &str = include_str!("../../../models/catalog.yaml");

    fn section(name: &str) -> Vec<Node> {
        let table =
            pact_doc::parse_yaml(VECTORS, camino::Utf8Path::new("spec/hardware-fit.yaml")).unwrap();
        table.get(name).and_then(Node::as_list).unwrap().to_vec()
    }

    fn text(row: &Node, key: &str) -> String {
        let value = row.get(key).unwrap();
        value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string())
    }

    #[test]
    fn every_size_and_memory_in_the_shared_table_reads_as_it_says() {
        for row in section("sizes") {
            let (written, reads) = (text(&row, "written"), text(&row, "reads"));
            let want = (reads != "unknown").then(|| Proportion::whole(reads.parse().unwrap()));
            let got = if written == "unknown" {
                None
            } else {
                parameters(&written).map(|n| Proportion::whole(n.nearest_times(1, 1)))
            };
            assert_eq!(got, want, "size {written}");
        }
        for row in section("not-sizes") {
            assert_eq!(
                parameters(&text(&row, "written")),
                None,
                "{}",
                text(&row, "because")
            );
        }
        for row in section("memories") {
            let (written, reads) = (text(&row, "written"), text(&row, "reads"));
            let want = (reads != "unknown").then(|| reads.parse::<u64>().unwrap());
            let got = if written == "unknown" {
                None
            } else {
                bytes(&written)
            };
            assert_eq!(got, want, "memory {written}");
        }
        for row in section("not-memories") {
            assert_eq!(
                bytes(&text(&row, "written")),
                None,
                "{}",
                text(&row, "because")
            );
        }
    }

    fn checked(catalogue: &str) -> Diagnostics {
        let wrapped = format!(
            "models:\n{}",
            catalogue
                .lines()
                .map(|l| format!("  {l}\n"))
                .collect::<String>()
        );
        let doc = pact_doc::parse_yaml(&wrapped, camino::Utf8Path::new("workspace.yaml")).unwrap();
        let mut diags = Diagnostics::default();
        check(&doc, &mut diags);
        diags
    }

    #[test]
    fn a_figure_that_does_not_read_is_refused_where_it_is_written() {
        let diags = checked(
            "models:\n  m:\n    size: {value: 7.6 GB}\n    requires:\n      memory: {value: \"8\"}\n",
        );
        let rules: Vec<_> = diags.items().iter().map(|d| d.rule).collect();
        assert_eq!(
            rules,
            [
                "loader/a-parameter-count-that-does-not-read",
                "loader/a-memory-figure-that-does-not-read"
            ]
        );
        let fine = checked(
            "models:\n  m:\n    size: {value: 7.6B}\n    requires:\n      memory: {value: 4.7 GB}\n      accelerator: gpu\n  n:\n    size: {value: unknown}\n    requires:\n      memory: {value: unknown}\n",
        );
        assert!(fine.is_empty());
    }

    #[test]
    fn every_weight_in_the_shared_table_is_its_count_at_its_bits() {
        for row in section("weights") {
            let count = parameters(&text(&row, "parameters")).unwrap();
            let bits: u64 = text(&row, "bits").parse().unwrap();
            let want: u64 = text(&row, "bytes").parse().unwrap();
            assert_eq!(
                weight_bytes(count, bits),
                want,
                "{}",
                text(&row, "parameters")
            );
        }
    }

    fn unit_of(row: &Node) -> Unit {
        let u = row.get("unit").unwrap();
        let get = |k: &str| u.get(k).and_then(text_of);
        Unit {
            pods: get("pods").map_or(1, |p| p.parse().unwrap()),
            devices: get("devices").unwrap().parse().unwrap(),
            memory: get("memory").map(|m| bytes(&m).unwrap()),
            host_memory: get("host-memory").map(|m| bytes(&m).unwrap()),
            fraction: get("device-fraction").map_or(1.0, |f| f.parse().unwrap()),
            share: get("share").map_or(1.0, |f| f.parse().unwrap()),
            cpu: get("kind").as_deref() == Some("cpu"),
        }
    }

    #[test]
    fn every_unit_in_the_shared_table_fits_as_it_says() {
        for row in section("units") {
            let why = text(&row, "because");
            let unit = unit_of(&row);
            let terms: Vec<Term> = row
                .get("terms")
                .and_then(Node::as_list)
                .unwrap()
                .iter()
                .map(|t| {
                    let amount = text(t, "amount");
                    Term {
                        what: text(t, "what"),
                        bytes: (amount != "unknown").then(|| bytes(&amount).unwrap()),
                        on_host: t.get("lives-on").and_then(text_of).as_deref() == Some("host"),
                    }
                })
                .collect();
            let verdicts = decide(&unit, &terms);
            let over = verdicts
                .iter()
                .find_map(|(host, f)| matches!(f, Fit::Over { .. }).then_some((*host, f.clone())));
            let got = if over.is_some() {
                "no"
            } else if verdicts
                .iter()
                .any(|(_, f)| matches!(f, Fit::Unknown { .. }))
            {
                "unknown"
            } else if verdicts.is_empty() {
                "undecided"
            } else {
                "yes"
            };
            assert_eq!(got, text(&row, "fits"), "{why}");
            if let Some((on_host, Fit::Over { need, have })) = over {
                assert_eq!(
                    if on_host { "host" } else { "device" },
                    text(&row, "on"),
                    "{why}"
                );
                if row.get("says").is_some() {
                    assert_eq!(
                        over_message("p", "c", &unit, &terms, on_host, need, have),
                        text(&row, "says"),
                        "{why}"
                    );
                }
            }
        }
    }

    const CATALOGUE: &str = "\
models:
  m:
    size: {value: 7B}
    checkpoint-precision: bf16
engines:
  e:
    precisions: {bf16: {source: s, bits: 16}}
    keeps: {kv: {source: s}, states: {source: s, per-token: 1 MB}}
    memory:
      terms:
        kv: {source: s, amount: 40 GB, per: device}
        staging: {source: s, amount: 8 GB, lives-on: host}
        context: {source: s, amount: unknown}
        loose: {source: s}
deployments:
  d:
    expects:
      requests:
        - {share: 1, in: {text-tokens: {at-most: 1000}}, out: {text-tokens: {at-most: 500}}}
    keeps:
      convs:
        kind: kv
        tiers:
          device: {medium: device, holds: 12 GB}
          host: {medium: host, holds: 256 GB}
    pools:
      p: {engine: e, models: [m], unit: {devices-per-pod: 2}}
";

    #[test]
    fn the_budget_sums_its_terms_in_the_order_the_table_names() {
        let root = pact_doc::parse_yaml(CATALOGUE, camino::Utf8Path::new("catalog.yaml")).unwrap();
        let schema = pact_schema::Schema::new();
        let cat = Catalogue::new(&root, &schema);
        let deployment = cat.deployment("d").unwrap();
        let pool = deployment.get("pools").and_then(|p| p.get("p")).unwrap();
        let terms = terms_of(&cat, deployment, "p", pool, 2);
        let kind = |t: &Term| {
            if t.what.starts_with("weights") {
                "weights"
            } else if t.what.starts_with("kept") {
                "kept"
            } else if t.what.contains("of one request") {
                "one-request"
            } else {
                "engine"
            }
        };
        let mut order: Vec<&str> = terms.iter().map(kind).collect();
        order.dedup();
        let table: Vec<String> = pact_doc::parse_yaml(VECTORS, camino::Utf8Path::new("h.yaml"))
            .unwrap()
            .get("budget")
            .and_then(|b| b.get("terms"))
            .and_then(Node::as_list)
            .unwrap()
            .iter()
            .map(|t| text(t, "term"))
            .collect();
        assert_eq!(order, table);
        let amounts: Vec<(Option<u64>, bool)> =
            terms.iter().map(|t| (t.bytes, t.on_host)).collect();
        assert_eq!(
            amounts,
            [
                (Some(14_000_000_000), false), // 7B at 16 bits
                (Some(80_000_000_000), false), // 40 GB per device, two devices
                (Some(8_000_000_000), true),   // on the machine
                (None, false),                 // written unknown
                (Some(12_000_000_000), false), // the device tier
                (Some(256_000_000_000), true), // the host tier, on the machine
                (Some(1_500_000_000), false),  // 1500 tokens of the kind nothing above sets aside for
            ],
            "a term with no amount is left out: {terms:?}"
        );
    }

    #[test]
    fn an_engine_that_lists_no_kv_term_has_none_summed() {
        let encoder = CATALOGUE
            .replace("        kv: {source: s, amount: 40 GB, per: device}\n", "")
            .replace("    keeps: {kv: {source: s}, states: {source: s, per-token: 1 MB}}\n", "");
        let root = pact_doc::parse_yaml(&encoder, camino::Utf8Path::new("catalog.yaml")).unwrap();
        let schema = pact_schema::Schema::new();
        let cat = Catalogue::new(&root, &schema);
        let deployment = cat.deployment("d").unwrap();
        let pool = deployment.get("pools").and_then(|p| p.get("p")).unwrap();
        let terms = terms_of(&cat, deployment, "p", pool, 2);
        assert!(
            terms
                .iter()
                .all(|t| !t.what.contains("kv") && !t.what.starts_with("kept")),
            "{terms:?}"
        );
    }

    #[test]
    fn every_figure_the_distribution_ships_reads() {
        let doc = pact_doc::parse_yaml(
            &format!(
                "models:\n{}",
                SHIPPED
                    .lines()
                    .map(|l| format!("  {l}\n"))
                    .collect::<String>()
            ),
            camino::Utf8Path::new("w.yaml"),
        )
        .unwrap();
        let mut diags = Diagnostics::default();
        check(&doc, &mut diags);
        assert!(diags.is_empty(), "{:?}", diags.items());
    }
}
