//! A deployment publishes its row (docs/101 §5.2): what each catalogue row
//! it serves would say once published, every figure naming the measurement
//! it came from, the price callers are charged carried as the row writes
//! it, and what serving costs the host beside it as a report.
//!
//! What is read, and from where:
//!
//! | Row field | From |
//! |---|---|
//! | `served-by.{runtime, deployment, called-as, serves}` | the engine of the pool that answers; the deployment's name; the row's own line (`called-as`, else the row's name; `serves`, else the route's `api`) |
//! | `served-by.endpoint` | never: the address is the runtime's to write, so it is listed unknown |
//! | `capabilities.context-window` | the window **as served**: the measurement's `served-window`, else the neutral setting [`WINDOW_SETTING`] every pool loading the model writes (the smallest), else unknown |
//! | `capabilities.tool-calling` | for a language row: `single` when every answering pool reads tool calls with a reader its engine lists (`speaks.tool-calls`, under `parsers.tool-calls`), else `none`. Several calls at once (`parallel`) is a fact no record carries, so it is never published |
//! | `speed.first-words-within` | the measurement's `input-seconds`, read at the load's typical input ([`super::curve::Curve::at`]): the largest `typical` of the first quantity, in the schema's order, the request shapes carry in. Above the longest input measured it is unknown |
//! | `cost` | the row's own `cost:`, as written: what callers are charged |
//! | cost to serve | a report, never the price: Σ over the pools' floors of devices × the class's `price` for the request's `quota` (`on-demand` when it says none) ÷ the measured `throughput`, at `driven-at-concurrency` |
//!
//! A measurement that names no `harness` or `sample-size` publishes nothing
//! and is refused. A revision's `predicted:` is never read here: a
//! prediction is never published as a figure.

use std::collections::BTreeSet;

use pact_loader::serving::capability::{Key, Lookup, lookup_under};
use pact_loader::serving::exposure::money_per_hour;
use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};
use pact_loader::serving::{Catalogue, at, quantities, text_of, words};
use serde_json::{Map, Value, json};

use super::PublishedRow;
use super::curve::{money_text, seconds_text};
use super::measured::Measured;

/// The neutral setting a pool writes the context window it serves under,
/// mapped to the engine's own flag by its record (docs/101 §4.11e).
pub const WINDOW_SETTING: &str = "context.window";

/// The kind of capacity a device is paid for when its request names none.
pub const DEFAULT_QUOTA: &str = "on-demand";

/// The rows `rd`'s measurements publish, one per model its own pools load,
/// sorted by model.
pub fn publish(cat: &Catalogue, rd: &ResolvedDeployment) -> Vec<PublishedRow> {
    let measured = Measured::of(cat, &rd.deployment);
    let usable = measured.as_ref().filter(|m| m.names_its_measurement());
    let refusals: Vec<crate::Refusal> = measured
        .as_ref()
        .filter(|m| !m.names_its_measurement() && m.writes_figures())
        .map(|m| vec![m.refusal()])
        .unwrap_or_default();
    let models: BTreeSet<&str> = own_pools(rd).flat_map(|p| p.models.iter().map(String::as_str)).collect();
    let cost_to_serve = usable.and_then(|m| cost_to_serve(cat, rd, m));
    models
        .into_iter()
        .map(|model| {
            let mut unknown: Vec<String> = Vec::new();
            let served_by = served_by(cat, rd, model, &mut unknown);
            let capabilities = capabilities(cat, rd, model, usable, &mut unknown);
            let speed = speed(cat, rd, usable, &mut unknown);
            let cost = match cat.model(model).and_then(|r| r.get("cost")) {
                Some(c) => c.to_json(),
                None => {
                    unknown.push("cost".to_string());
                    Value::Null
                }
            };
            if cost_to_serve.is_none() {
                unknown.push("cost-to-serve".to_string());
            }
            unknown.sort();
            PublishedRow {
                model: model.to_string(),
                served_by,
                capabilities,
                speed,
                cost,
                cost_to_serve: cost_to_serve.clone(),
                unknown,
                refusals: refusals.clone(),
            }
        })
        .collect()
}

/// The pools the deployment runs itself, by name.
fn own_pools(rd: &ResolvedDeployment) -> impl Iterator<Item = &PoolNode> {
    rd.pools.iter().filter(|p| !p.outside)
}

/// The pools that load `model`, by name.
fn loading<'r>(rd: &'r ResolvedDeployment, model: &str) -> Vec<&'r PoolNode> {
    own_pools(rd).filter(|p| p.models.iter().any(|m| m == model)).collect()
}

/// The pools loading `model` that run the work the route answers from, or
/// every pool loading it when no work is named.
fn answering<'r>(rd: &'r ResolvedDeployment, model: &str) -> Vec<&'r PoolNode> {
    let all = loading(rd, model);
    let Some(work) = rd.route.answers_from.as_deref() else {
        return all;
    };
    let these: Vec<&PoolNode> = all.iter().copied().filter(|p| p.runs.iter().any(|w| w == work)).collect();
    if these.is_empty() { all } else { these }
}

fn served_by(cat: &Catalogue, rd: &ResolvedDeployment, model: &str, unknown: &mut Vec<String>) -> Value {
    let line = cat
        .model(model)
        .and_then(|r| r.get("served-by"))
        .and_then(pact_doc::Node::as_list)
        .into_iter()
        .flatten()
        .find(|l| l.get("deployment").and_then(text_of).as_deref() == Some(rd.deployment.as_str()));
    let runtime = answering(rd, model).first().map(|p| p.engine.name.clone());
    let called_as = line.and_then(|l| l.get("called-as")).and_then(text_of).unwrap_or_else(|| model.to_string());
    let written = line.map(|l| words(l.get("serves"))).unwrap_or_default();
    let serves: Option<Vec<String>> = if written.is_empty() { rd.route.api.clone().map(|a| vec![a]) } else { Some(written) };
    unknown.push("served-by.endpoint".to_string());
    if serves.is_none() {
        unknown.push("served-by.serves".to_string());
    }
    let mut out = Map::new();
    out.insert("runtime".into(), json!(runtime));
    out.insert("deployment".into(), json!(rd.deployment));
    out.insert("called-as".into(), json!(called_as));
    if let Some(s) = serves {
        out.insert("serves".into(), json!(s));
    }
    Value::Object(out)
}

/// The capability key of a resolved pool, as the checker would build it.
fn key_of(pool: &PoolNode) -> Key {
    let k = &pool.engine.key;
    Key {
        engine: k.engine.clone(),
        platform: k.platform.as_ref().and_then(|p| Some((p.name.clone(), p.version.clone()?))),
        device_class: k.device_class.clone(),
        connector: k.connector.clone(),
        layout: k.layout.clone(),
    }
}

fn capabilities(cat: &Catalogue, rd: &ResolvedDeployment, model: &str, m: Option<&Measured>, unknown: &mut Vec<String>) -> Value {
    let mut out = Map::new();
    let pools = loading(rd, model);
    let window = m.and_then(|m| m.served_window.map(|w| m.figure(w.to_string()))).or_else(|| {
        let set: Vec<(String, u64)> = pools
            .iter()
            .filter_map(|p| {
                let s = p.engine.settings.iter().find(|s| s.neutral == WINDOW_SETTING)?;
                Some((p.name.clone(), s.value.trim().parse::<u64>().ok()?))
            })
            .collect();
        if pools.is_empty() || set.len() != pools.len() {
            return None;
        }
        let (pool, smallest) = set.iter().min_by_key(|(p, w)| (*w, p.clone()))?;
        Some(json!({
            "value": smallest.to_string(),
            "provenance": {
                "source": format!(
                    "deployments/{}: the setting `{WINDOW_SETTING}` of pool '{pool}', as applied",
                    rd.deployment
                ),
            },
        }))
    });
    match window {
        Some(w) => {
            out.insert("context-window".into(), w);
        }
        None => unknown.push("capabilities.context-window".to_string()),
    }
    let kind = cat.model(model).and_then(|r| r.get("kind")).and_then(text_of);
    if kind.as_deref().is_none_or(|k| k == "language") {
        match tool_calling(cat, rd, model) {
            Some(word) => {
                out.insert("tool-calling".into(), json!(word));
            }
            None => unknown.push("capabilities.tool-calling".to_string()),
        }
    }
    Value::Object(out)
}

/// `single` when every pool that answers reads tool calls with a reader its
/// engine lists, `none` when one does not; `None` when an engine has no
/// record to ask.
fn tool_calling(cat: &Catalogue, rd: &ResolvedDeployment, model: &str) -> Option<&'static str> {
    let pools = answering(rd, model);
    if pools.is_empty() {
        return None;
    }
    let mut every = true;
    for p in pools {
        let reader = rd
            .field(&format!("pools.{}.speaks.tool-calls", p.name))
            .and_then(|f| f.value.as_str().map(str::to_string));
        let listed = match reader {
            None => false,
            Some(r) => match lookup_under(cat, &key_of(p), "parsers.tool-calls", &r) {
                Lookup::Listed(_) => true,
                Lookup::NotListed => false,
                Lookup::NoRecord => return None,
            },
        };
        every &= listed;
    }
    Some(if every { "single" } else { "none" })
}

/// The largest typical input the load's request shapes carry, in the first
/// quantity (in the schema's order) any of them carries in.
pub fn typical_input(cat: &Catalogue, rd: &ResolvedDeployment) -> Option<(String, f64)> {
    let shapes = rd.field("expects.requests")?.value.as_array()?.clone();
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse::<f64>().ok());
    for q in quantities(cat.schema) {
        let typical = shapes
            .iter()
            .filter_map(|s| number(s.get("in")?.get(&q)?.get("typical")?))
            .fold(None, |a: Option<f64>, n| Some(a.map_or(n, |a| a.max(n))));
        if let Some(t) = typical {
            return Some((q, t));
        }
    }
    None
}

fn speed(cat: &Catalogue, rd: &ResolvedDeployment, m: Option<&Measured>, unknown: &mut Vec<String>) -> Value {
    let mut out = Map::new();
    let first = m.and_then(|m| {
        let (_, typical) = typical_input(cat, rd)?;
        let s = m.input_seconds.as_ref()?.at(typical)?;
        Some(m.figure(seconds_text(s)))
    });
    match first {
        Some(f) => {
            out.insert("first-words-within".into(), f);
        }
        None => unknown.push("speed.first-words-within".to_string()),
    }
    Value::Object(out)
}

/// What serving costs the host at the measured load: a report, never a
/// price. `None` when a device's price, a currency, or the throughput is not
/// known.
fn cost_to_serve(cat: &Catalogue, rd: &ResolvedDeployment, m: &Measured) -> Option<Value> {
    if m.throughput.is_empty() {
        return None;
    }
    let cluster = cat.cluster(&rd.cluster.name)?;
    let mut devices = Vec::new();
    let mut per_hour = 0.0;
    let mut currency: Option<String> = None;
    for p in own_pools(rd) {
        let floor = p.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1).max(0) as u64;
        if p.assignment.is_empty() {
            return None;
        }
        let requests = rd
            .field(&format!("pools.{}.runs-on.devices", p.name))
            .and_then(|f| f.value.as_array().cloned())
            .unwrap_or_default();
        for g in &p.assignment {
            let members = g.members_at_least.map_or(floor, |n| n.max(0) as u64);
            let count = members * g.devices_per_member;
            let quota = requests
                .iter()
                .find(|r| r.get("class").and_then(Value::as_str) == Some(g.class.as_str()))
                .and_then(|r| r.get("quota")?.as_str().map(str::to_string))
                .unwrap_or_else(|| DEFAULT_QUOTA.to_string());
            let written = at(cluster, &format!("devices.{}.price.{quota}.value", g.class)).and_then(text_of)?;
            let (amount, cur) = money_per_hour(&written)?;
            if currency.as_ref().is_some_and(|c| *c != cur) {
                return None;
            }
            currency = Some(cur.clone());
            per_hour += amount * count as f64;
            devices.push(json!({
                "pool": p.name,
                "class": g.class,
                "count": count,
                "quota": quota,
                "each-per-hour": money_text(amount, &cur),
                "per-hour": money_text(amount * count as f64, &cur),
            }));
        }
    }
    let currency = currency?;
    let mut per_unit = Map::new();
    let mut per_million = Map::new();
    for (q, rate) in &m.throughput {
        let each = per_hour / (rate * 3600.0);
        per_unit.insert(q.clone(), json!(money_text(each, &currency)));
        per_million.insert(q.clone(), json!(money_text(each * 1e6, &currency)));
    }
    Some(json!({
        "source": m.file(),
        "at-concurrency": m.concurrency,
        "devices": devices,
        "per-hour": money_text(per_hour, &currency),
        "throughput": m.throughput,
        "per-unit": per_unit,
        "per-million": per_million,
        "says": "what serving costs the host at the measured load — a report, never the price callers are charged",
    }))
}
