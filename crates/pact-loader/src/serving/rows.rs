//! **Catalogue rows** of the serving extension (docs/101,
//! docs/102).
//!
//! The model rows of a host's catalogue and their `served-by:` lines: which
//! deployment serves a row and where, the prices a row may carry once, the
//! parts a row is made of, and what a deployment publishes back. The same
//! module holds the rules a WORKSPACE's catalogue is held to on this subject,
//! through [`check_workspace`], which `pact check` runs on every workspace.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/two-regions-for-one-deployment` | one `served-by:` line names both a `deployment:` and a `region:` |
//! | `loader/two-prices-for-one-thing` | a row prices text in `cost.per` and also per million tokens |
//! | `loader/a-price-that-does-not-read` | a `cost.per` price that is neither an amount of money (`0.003 USD`, as a cost ceiling reads it) at or above nothing, nor `unknown` |
//! | `serving/a-part-the-model-does-not-have` | a work's `uses-part:` names no part of its model's row |
//! | `serving/a-published-figure-that-does-not-read` | a `measurements/` figure below nothing; an `input-seconds` or `output-per-second` key that is not an input length (a whole number); a `per-class` key that is no device class of the measured deployment's cluster |
//! | `serving/a-published-figure-with-no-measurement` | a `measurements/` record publishes a figure and does not say how it was measured |
//! | `serving/a-served-by-line-its-deployment-does-not-bear-out` | a `served-by:` line names a deployment none of whose pools it runs itself lists the row's model under `models:`, or a `runtime:` that is not the `engine:` of such a pool |
//! | `serving/a-research-deployment-is-never-bound` (note) | a row is served by a deployment that uses a research package or a research engine |
//!
//! Two more refusals of this seam are data, not code, and so are not here:
//! a `served-by.deployment` that names no deployment is `names: deployments`
//! (`schema/no-such-name`), and a `measurements/` record named after no
//! deployment is `key-names: deployments`. The host's half written in a
//! workspace — `deployment:` on a row, a `deployments:` map, a `deployment`
//! block in a `.pact` file — is `host-only: yes` (`schema/a-machine-in-the-tree`).
//!
//! # Why each one is Rust
//!
//! - **Two regions.** No attribute says "not both": `needs-also:` asks for a
//!   partner, never forbids one. The region belongs to the cluster the
//!   deployment runs on (R61: one fact, one place).
//! - **Two prices.** The two lines are in different groups (`model-cost` and
//!   `quantity-prices`), and the pairing — `text-tokens` with the input and
//!   output prices, `cached-text-tokens` with the cache-read price — is a fact
//!   about what the words mean, not about either field.
//! - **Parts.** `names:` resolves a name against a map reached by a path. The
//!   parts a work may use are those of the row its model names, which is found
//!   by the VALUE of another line (`work.model`, or the pool that runs it).
//! - **Measurements.** Whether a record publishes anything depends on which of
//!   its fields are written, and `needed-when:` reads one field's value.
//! - **Served by.** The row says which deployment serves it and with which
//!   runtime; the deployment's pools say which models they load and on which
//!   engine. Two files, one fact: the row is held to the pools, after the
//!   packages are merged in.
//! - **Research.** A status two files away from the row: the row names a
//!   deployment, the deployment names a package or an engine, and that names
//!   its status.
//!
//! Every check here skips what the schema already refused — a deployment, a
//! model or a record that does not exist — so one mistake gets one message.

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;
use pact_schema::Schema;

use super::{Catalogue, Merged, span_of, text_of, words};

const TWO_REGIONS: &str = "loader/two-regions-for-one-deployment";
const TWO_PRICES: &str = "loader/two-prices-for-one-thing";
const PRICE: &str = "loader/a-price-that-does-not-read";
const FIGURE: &str = "serving/a-published-figure-that-does-not-read";
const NO_SUCH_PART: &str = "serving/a-part-the-model-does-not-have";
const UNMEASURED: &str = "serving/a-published-figure-with-no-measurement";
const RESEARCH: &str = "serving/a-research-deployment-is-never-bound";
const NOT_BORNE_OUT: &str = "serving/a-served-by-line-its-deployment-does-not-bear-out";

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    if let Some(models) = cat.models() {
        for (name, entry) in models {
            regions(cat, name, &entry.node, diags);
            prices(name, &entry.node, diags);
            research(cat, name, &entry.node, diags);
            served_by(name, &entry.node, resolved, diags);
        }
    }
    for deployment in resolved {
        parts(cat, deployment, diags);
    }
    measurements(cat, diags);
}

/// The rules of this module that hold of a WORKSPACE's own catalogue rows
/// (`models/catalog.yaml`, `workspace.models:`), against the distribution's
/// catalogue `builtin`. Run by `pact check` on every workspace, after the
/// schema.
///
/// Only the price rule can fire here. A workspace row cannot name a
/// deployment (`host-only:`), so it has no region to write twice, no work to
/// use a part, and nothing published. The distribution's own rows are not held
/// to it here: they are checked as a catalogue, by [`check`].
pub fn check_workspace(root: &Node, _schema: &Schema, _builtin: &str, diags: &mut Diagnostics) {
    let rows = root
        .get("models")
        .and_then(|catalogue| catalogue.get("models"))
        .and_then(Node::as_map);
    for (name, entry) in rows.into_iter().flatten() {
        prices(name, &entry.node, diags);
    }
}

/// Names in quotes, as a sentence lists them: `'a', 'b' and 'c'`.
fn listed(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => quoted.concat(),
    }
}

// ── serving/a-served-by-line-its-deployment-does-not-bear-out ───────────────

/// A `served-by:` line naming a deployment is held to what that deployment
/// runs: one of its own pools (not one marked `outside:`) loads the model —
/// under `models:`, or as an adapter under `adapters.loaded.<a>.model`
/// (docs/101 §4.11g: an adapter is a row of its own, served by its base
/// model's deployment) — and the line's `runtime:` is that pool's engine. A
/// deployment the catalogue lacks is the schema's (`names: deployments`).
fn served_by(model: &str, row: &Node, resolved: &[Merged], diags: &mut Diagnostics) {
    for line in row.get("served-by").and_then(Node::as_list).into_iter().flatten() {
        let Some(named) = line.get("deployment").and_then(text_of) else {
            continue;
        };
        let Some(deployment) = resolved.iter().find(|r| !r.is_fixture && r.name == named) else {
            continue;
        };
        let pools = deployment.node.get("pools").and_then(Node::as_map);
        let loading: Vec<(&str, bool, Option<String>)> = pools
            .into_iter()
            .flatten()
            .filter(|(_, e)| words(e.node.get("models")).iter().any(|m| m == model) || loads_as_adapter(&e.node, model))
            .map(|(p, e)| {
                (
                    p.as_str(),
                    e.node.get("outside").and_then(text_of).as_deref() == Some("yes"),
                    e.node.get("engine").and_then(text_of),
                )
            })
            .collect();
        let own: Vec<&(&str, bool, Option<String>)> = loading.iter().filter(|(_, outside, _)| !outside).collect();
        let at = span_of(line, "deployment").unwrap_or_else(|| line.span.clone());
        if own.is_empty() {
            let why = match loading.first() {
                Some((pool, _, _)) => format!(
                    "Its pool '{pool}' lists '{model}', and is marked `outside: yes`: the \
                     deployment hands that work to a pool it does not run."
                ),
                None => format!("None of its pools lists '{model}' under `models:`."),
            };
            diags.push(Diagnostic::error(
                NOT_BORNE_OUT,
                at,
                format!(
                    "This way of serving '{model}' names the deployment '{named}', and                      '{named}' does not load '{model}'. {why} A row says what serves it, and                      the deployment has to bear that out."
                ),
                format!(
                    "Name the deployment that loads '{model}', or add '{model}' to the                      `models:` of the pool of '{named}' that serves it."
                ),
            ));
            continue;
        }
        let Some(runtime) = line.get("runtime").and_then(text_of) else {
            continue;
        };
        let engines: Vec<String> = own.iter().filter_map(|(_, _, e)| e.clone()).collect();
        if engines.is_empty() || engines.contains(&runtime) {
            continue;
        }
        let names: Vec<&str> = engines.iter().map(String::as_str).collect();
        diags.push(Diagnostic::error(
            NOT_BORNE_OUT,
            span_of(line, "runtime").unwrap_or_else(|| line.span.clone()),
            format!(
                "This way of serving '{model}' says it runs on '{runtime}' in the deployment                  '{named}', and the pools of '{named}' that load '{model}' run {}. The engine is                  written in two places, and these two disagree.",
                listed(&names)
            ),
            format!("Write `runtime: {}` on this line.", engines[0]),
        ));
    }
}

/// Whether `pool` loads `model` as an adapter (`adapters.loaded.<a>.model`).
fn loads_as_adapter(pool: &Node, model: &str) -> bool {
    pool.get("adapters")
        .and_then(|a| a.get("loaded"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .any(|(_, a)| a.node.get("model").and_then(text_of).as_deref() == Some(model))
}

// ── loader/two-regions-for-one-deployment ──────────────────────────────────

/// A `served-by:` line that names a deployment says where the model runs
/// through that deployment's cluster. A `region:` beside it is the same fact a
/// second time, free to disagree with the first.
fn regions(cat: &Catalogue, model: &str, row: &Node, diags: &mut Diagnostics) {
    for line in row.get("served-by").and_then(Node::as_list).into_iter().flatten() {
        let (Some(deployment), Some(region)) = (line.get("deployment"), line.get("region")) else {
            continue;
        };
        let (Some(named), Some(written)) = (text_of(deployment), text_of(region)) else {
            continue;
        };
        let Some(at) = span_of(line, "region") else {
            continue;
        };
        let cluster = cat
            .deployment(&named)
            .and_then(|d| d.get("cluster"))
            .and_then(text_of);
        let fix = match &cluster {
            Some(cluster) => format!(
                "Take `region: {written}` out of this line. The deployment runs on the cluster \
                 '{cluster}', so write `region: {written}` in `clusters/{cluster}/cluster.yaml` if \
                 it does not say so already."
            ),
            None => format!(
                "Take `region: {written}` out of this line, and write `region: {written}` in the \
                 record of the cluster the deployment runs on."
            ),
        };
        let mut d = Diagnostic::error(
            TWO_REGIONS,
            at,
            format!(
                "This way of serving '{model}' names the deployment '{named}' and also the region \
                 '{written}'. A deployment runs on a cluster, and the cluster's record says which \
                 region it is in, so the region would be written in two places that can disagree."
            ),
            fix,
        );
        if let Some(prior) = span_of(line, "deployment") {
            d = d.with_related(prior, "the deployment, whose cluster says where it runs");
        }
        diags.push(d);
    }
}

// ── loader/two-prices-for-one-thing ────────────────────────────────────────

/// Each price `cost.per` may hold that a per-million field of `model-cost`
/// already holds: the quantity under `per:`, and the fields that price it.
const PRICED_TWICE: &[(&str, &[&str], &str)] = &[
    (
        "text-tokens",
        &["input-per-mtok", "output-per-mtok"],
        "a token of text",
    ),
    (
        "cached-text-tokens",
        &["cache-read-per-mtok"],
        "a token of text served from a cache",
    ),
];

/// A quantity is priced in one place. `input-per-mtok` and its siblings stay
/// exactly what they were (docs/101 §4.12g), so a token price under `per:` is
/// a second price for a thing the row already prices — and the two can
/// disagree about what a caller is charged.
fn prices(model: &str, row: &Node, diags: &mut Diagnostics) {
    let Some(cost) = row.get("cost") else {
        return;
    };
    let Some(per) = cost.get("per") else {
        return;
    };
    for (quantity, entry) in per.as_map().into_iter().flatten() {
        let Some(written) = text_of(&entry.node) else {
            continue; // not text: the schema's refusal
        };
        if written == "unknown" {
            continue;
        }
        let read = pact_schema::coerce::check(&entry.node, &pact_schema::Ty::Money);
        let why = match read {
            Some(pact_schema::coerce::Coerced::Money { amount, .. }) if amount >= 0.0 => continue,
            Some(_) => "a price is never below nothing",
            None => "a price is an amount and a currency",
        };
        diags.push(Diagnostic::error(
            PRICE,
            entry.key_span.clone(),
            format!("'{model}' prices '{quantity}' at `{written}`, which does not read: {why}."),
            format!("Write what one unit costs — `{quantity}: 0.003 USD` — or `{quantity}: unknown`."),
        ));
    }
    for (quantity, fields, what) in PRICED_TWICE {
        if per.get(quantity).is_none() {
            continue;
        }
        let beside: Vec<&str> = fields.iter().copied().filter(|f| cost.get(f).is_some()).collect();
        if beside.is_empty() {
            continue;
        }
        let Some(at) = span_of(per, quantity) else {
            continue;
        };
        let named = listed(&beside);
        let keep = beside
            .iter()
            .map(|f| format!("`{f}: …`"))
            .collect::<Vec<_>>()
            .join(" and ");
        let mut d = Diagnostic::error(
            TWO_PRICES,
            at,
            format!(
                "'{model}' prices {what} twice: as '{quantity}' under 'per', and as {named} on the \
                 same row. A caller can be charged only one of them."
            ),
            format!(
                "Take `{quantity}:` out of `per:` and keep {keep}, which price it per million \
                 tokens. `per:` is for what is not priced per million tokens — `images: 0.003 USD`."
            ),
        );
        for field in &beside {
            if let Some(other) = span_of(cost, field) {
                d = d.with_related(other, "the same thing, priced here");
            }
        }
        diags.push(d);
    }
}

// ── serving/a-part-the-model-does-not-have ─────────────────────────────────

/// A work that runs one part of a model names a part the model's row has.
fn parts(cat: &Catalogue, deployment: &Merged, diags: &mut Diagnostics) {
    let Some(work) = deployment.node.get("work").and_then(Node::as_map) else {
        return;
    };
    for (name, entry) in work {
        let Some(used) = entry.node.get("uses-part") else {
            continue;
        };
        let Some(part) = text_of(used) else {
            continue;
        };
        let Some(model) = model_of(&deployment.node, name, &entry.node) else {
            // No single model: `work.model` is not written and the pools that
            // run this work name none, or several. Which part is meant cannot
            // be asked of a row nobody named.
            continue;
        };
        let Some(row) = cat.model(&model) else {
            // `names: models` has refused it already.
            continue;
        };
        let has: Vec<&str> = row
            .get("parts")
            .and_then(Node::as_map)
            .map(|p| p.keys().map(String::as_str).collect())
            .unwrap_or_default();
        if has.contains(&part.as_str()) {
            continue;
        }
        let (message, fix) = if has.is_empty() {
            (
                format!(
                    "The work '{name}' runs the part '{part}' of '{model}', and the row of \
                     '{model}' names no parts: it is served whole."
                ),
                format!(
                    "Take `uses-part: {part}` out, so '{name}' runs the whole model, or name the \
                     model's parts on its row in `catalog.yaml` — `parts: {{{part}: {{does: \
                     {name}}}}}`."
                ),
            )
        } else {
            let named = listed(&has);
            let near = pact_schema::suggest::closest(&part, &has).unwrap_or(has[0]);
            (
                format!(
                    "The work '{name}' runs the part '{part}' of '{model}', and the row of \
                     '{model}' has no such part. Its parts are {named}."
                ),
                format!(
                    "Name one of its parts — `uses-part: {near}` — or add '{part}' under `parts:` \
                     on the row of '{model}' in `catalog.yaml`."
                ),
            )
        };
        diags.push(Diagnostic::error(NO_SUCH_PART, used.span.clone(), message, fix));
    }
}

/// The one model a work runs: its own `model:`, or else the model of the pools
/// that run it, when together they name exactly one.
fn model_of(deployment: &Node, work: &str, written: &Node) -> Option<String> {
    if let Some(model) = written.get("model").and_then(text_of) {
        return Some(model);
    }
    let mut models: Vec<String> = Vec::new();
    for (_, pool) in deployment.get("pools").and_then(Node::as_map).into_iter().flatten() {
        if !words(pool.node.get("runs")).iter().any(|w| w == work) {
            continue;
        }
        for model in words(pool.node.get("models")) {
            if !models.contains(&model) {
                models.push(model);
            }
        }
    }
    match models.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

// ── serving/a-published-figure-with-no-measurement ─────────────────────────

/// The figures a measurement record publishes — what a resolver would read as
/// a fact about the deployment. `driven-at-concurrency` and `statistic` are
/// not among them: they say how the figures were taken, and alone they
/// publish nothing.
const FIGURES: &[&str] = &["input-seconds", "output-per-second", "per-class", "prefix-reuse"];

/// A figure that comes up from serving names the measurement it came from
/// (docs/101 §5.2, docs/26 §6a): the harness, and how many requests. A figure
/// with neither is a prediction wearing a figure's name.
/// Each published figure reads as what it is: an input length to a figure
/// at or above nothing, or a device class of the measured deployment's
/// cluster to one.
fn figures_read(cat: &Catalogue, deployment: &str, record: &Node, diags: &mut Diagnostics) {
    let classes: Option<Vec<String>> = cat
        .deployment(deployment)
        .and_then(|d| d.get("cluster"))
        .and_then(text_of)
        .and_then(|c| cat.cluster(&c))
        .and_then(|c| c.get("devices"))
        .and_then(Node::as_map)
        .map(|m| m.keys().cloned().collect());
    for field in ["input-seconds", "output-per-second", "per-class"] {
        for (key, entry) in record.get(field).and_then(Node::as_map).into_iter().flatten() {
            let value = text_of(&entry.node).and_then(|t| t.parse::<f64>().ok());
            let bad_key = match field {
                "per-class" => classes.as_ref().is_some_and(|c| !c.contains(key)),
                _ => key.trim().parse::<u64>().is_err(),
            };
            let why = if bad_key && field == "per-class" {
                format!(
                    "'{key}' is no device class of the cluster '{deployment}' runs on{}",
                    classes
                        .as_ref()
                        .map(|c| format!(" (its classes are {})", c.join(", ")))
                        .unwrap_or_default()
                )
            } else if bad_key {
                format!("'{key}' is not an input length, a whole number of the input's units")
            } else if value.is_some_and(|v| v < 0.0) {
                "a figure is never below nothing".to_string()
            } else {
                continue; // a value that is not a number is the schema's refusal
            };
            diags.push(Diagnostic::error(
                FIGURE,
                entry.key_span.clone(),
                format!("The figure under `{field}` at '{key}' does not read: {why}."),
                match field {
                    "per-class" => "Key each figure by a device class of the deployment's cluster, \
                                    and write it at or above 0."
                        .to_string(),
                    _ => "Key each figure by an input length — `\"1000\": …` — and write it at or \
                          above 0."
                        .to_string(),
                },
            ));
        }
    }
}

fn measurements(cat: &Catalogue, diags: &mut Diagnostics) {
    for (deployment, entry) in cat.measurements().into_iter().flatten() {
        let record = &entry.node;
        figures_read(cat, deployment, record, diags);
        let published: Vec<&str> = FIGURES
            .iter()
            .copied()
            .filter(|f| record.get(f).is_some_and(publishes))
            .collect();
        if published.is_empty() {
            // Every figure unknown: nothing is claimed, so nothing needs a
            // measurement behind it.
            continue;
        }
        let Some(provenance) = record.get("provenance") else {
            // `provenance:` is `required:`; the schema has said so.
            continue;
        };
        let missing: Vec<&str> = ["harness", "sample-size"]
            .into_iter()
            // A blank harness names no harness.
            .filter(|f| provenance.get(f).and_then(text_of).is_none_or(|t| t.trim().is_empty()))
            .collect();
        if missing.is_empty() {
            continue;
        }
        let Some(at) = span_of(record, "provenance") else {
            continue;
        };
        let figures = listed(&published);
        let lacks = missing.iter().map(|f| format!("'{f}'")).collect::<Vec<_>>().join(" or ");
        let taken = how_taken(record);
        diags.push(Diagnostic::error(
            UNMEASURED,
            at,
            format!(
                "`measurements/{deployment}.yaml` publishes {figures}{taken}, and its provenance \
                 has no {lacks}. A figure that does not say how it was measured cannot be told \
                 from a prediction."
            ),
            "Say how it was measured under `provenance:` — `harness: a closed-loop run of 4 in \
             flight` and `sample-size: 200` — or take out each figure nobody has measured: a \
             figure left out is unknown."
                .to_string(),
        ));
    }
}

/// Whether one written field of a measurement claims something measured.
///
/// `prefix-reuse: none` is what every reader assumes of a deployment nobody
/// has measured (docs/26 §6c: derive with no reuse unless a row says
/// otherwise), so writing it claims nothing. `guaranteed` and `opportunistic`
/// say requests sharing a start were seen reusing it — a measured fact.
fn publishes(value: &Node) -> bool {
    match value.as_str().map(str::trim) {
        Some("guaranteed" | "opportunistic") => true,
        Some("none") => false,
        _ => true,
    }
}

/// How the figures were taken, as far as the record says: `, at p95 with 4 in
/// flight`.
fn how_taken(record: &Node) -> String {
    let statistic = record.get("statistic").and_then(text_of);
    let concurrency = record.get("driven-at-concurrency").and_then(text_of);
    match (statistic, concurrency) {
        (Some(s), Some(c)) => format!(" (at {s}, with {c} in flight)"),
        (Some(s), None) => format!(" (at {s})"),
        (None, Some(c)) => format!(" (with {c} in flight)"),
        (None, None) => String::new(),
    }
}

// ── serving/a-research-deployment-is-never-bound ───────────────────────────

/// Whether a status keeps what carries it from being bound. The three words
/// are `&status` in `spec/schema.yaml`: an engine's `kind:`, a package's and a
/// rewrite's `status:` (docs/101 §4.8, docs/102 §5.1).
fn never_bound(status: &str) -> bool {
    match status.trim() {
        "research" => true,
        // A released build and a service somebody runs are bound like
        // anything else; any other word the schema has refused already.
        "released" | "service" => false,
        _ => false,
    }
}

/// Why one deployment is research: the packages it uses and the engines its
/// pools run on whose status says so, in the order written.
fn research_reasons(cat: &Catalogue, deployment: &Node) -> Vec<String> {
    let mut reasons = Vec::new();
    for pin in deployment.get("uses").and_then(Node::as_list).into_iter().flatten() {
        let (Some(name), Some(version)) = (
            pin.get("package").and_then(text_of),
            pin.get("version").and_then(text_of),
        ) else {
            continue;
        };
        let status = cat
            .packages(&name, &version)
            .and_then(|p| p.get("status"))
            .and_then(text_of);
        if status.as_deref().is_some_and(never_bound) {
            reasons.push(format!("uses the research package '{name}@{version}'"));
        }
    }
    for (_, entry) in deployment.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let Some(engine) = entry.node.get("engine").and_then(text_of) else {
            continue;
        };
        let kind = cat.engine(&engine).and_then(|e| e.get("kind")).and_then(text_of);
        if kind.as_deref().is_some_and(never_bound) {
            let reason = format!("runs on the research engine '{engine}'");
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
    }
    reasons
}

/// A row served by a research deployment is checked like any other, and no
/// agent is ever bound to it through that line (docs/101 §4.8, docs/102 §5.1).
/// Said as a note: nothing is wrong with the catalogue, and the author should
/// not be surprised when no agent's call reaches it.
fn research(cat: &Catalogue, model: &str, row: &Node, diags: &mut Diagnostics) {
    for line in row.get("served-by").and_then(Node::as_list).into_iter().flatten() {
        let Some(named) = line.get("deployment") else {
            continue;
        };
        let Some(name) = text_of(named) else {
            continue;
        };
        let Some(deployment) = cat.deployment(&name) else {
            // `names: deployments` has refused it already.
            continue;
        };
        let reasons = research_reasons(cat, deployment);
        if reasons.is_empty() {
            continue;
        }
        diags.push(Diagnostic::note(
            RESEARCH,
            named.span.clone(),
            format!(
                "'{model}' is served here by '{name}', which {}. A research deployment is checked \
                 like any other and is never bound: no agent's call reaches '{model}' this way.",
                reasons.join(" and ")
            ),
            format!(
                "Nothing needs changing to keep it checked. For agents to be bound to it, serve \
                 '{model}' by a deployment whose engines and packages are `released` or \
                 `service` — `kind: released` on the engine's record."
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("catalog.yaml")).unwrap()
    }

    #[test]
    fn a_work_runs_the_one_model_its_pools_name() {
        let d = doc(
            "work:\n  a: {kind: a}\n  b: {kind: b, model: m2}\npools:\n  p:\n    runs: [a, b]\n    \
             models: [m1]\n  q:\n    runs: [a]\n    models: [m1]\n",
        );
        let a = d.get("work").unwrap().get("a").unwrap();
        let b = d.get("work").unwrap().get("b").unwrap();
        assert_eq!(model_of(&d, "a", a).as_deref(), Some("m1"));
        assert_eq!(model_of(&d, "b", b).as_deref(), Some("m2"));
        let two = doc("pools:\n  p: {runs: [a], models: [m1, m2]}\n");
        assert_eq!(model_of(&two, "a", &doc("kind: a\n")), None);
    }

    #[test]
    fn only_a_measured_reuse_is_a_figure() {
        assert!(publishes(&doc("guaranteed")));
        assert!(publishes(&doc("opportunistic")));
        assert!(!publishes(&doc("none")));
    }

    #[test]
    fn only_research_is_never_bound() {
        assert!(never_bound("research"));
        assert!(!never_bound("released"));
        assert!(!never_bound("service"));
    }
}
