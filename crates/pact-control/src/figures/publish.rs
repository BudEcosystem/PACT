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
//! | `speed.statistic` | the measurement's `statistic:` (phase 6, D12), beside `first-words-within` and on every figure's provenance; unknown, and said why, when the measurement states none |
//! | cost to serve | a report, never the price: Σ over the pools' floors of devices × the class's `price` for the request's `quota` (`on-demand` when it says none) ÷ the measured `throughput`, at `driven-at-concurrency`. A pool that sleeps when idle (`at-least: 0`) is priced **while serving**: the devices of `wakes-with` members (else one member) on its first assignment group, labelled `when-serving`, with what it costs idle (`when-idle`, nothing) beside it — never 0 or absent when a price and a throughput are known. When the cost cannot be worked out, why is said (`unknown-because`) |
//!
//! A measurement attaches by the revision it was taken at (`revision:`,
//! [`super::measured::taken_at`]), never by the deployment's name: one taken
//! at another revision, or naming none, publishes nothing, and each figure
//! it would have given is unknown with that as its reason.
//!
//! A measurement that names no `harness` or `sample-size` publishes nothing
//! and is refused. A revision's `predicted:` is never read here: a
//! prediction is never published as a figure.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::capability::{Key, Lookup, available, lookup_under};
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
    // A figure measured at another revision (or at none it names) is no
    // figure of this one: everything of it is unknown, and says why.
    let elsewhere = measured.as_ref().and_then(|m| m.taken_at(&pact_loader::serving::resolved::json::digest(rd)).err());
    let usable = measured.as_ref().filter(|m| m.names_its_measurement() && elsewhere.is_none());
    let refusals: Vec<crate::Refusal> = measured
        .as_ref()
        .filter(|m| !m.names_its_measurement() && m.writes_figures())
        .map(|m| vec![m.refusal()])
        .unwrap_or_default();
    let models: BTreeSet<&str> = own_pools(rd).flat_map(|p| p.models.iter().map(String::as_str)).collect();
    let cost_to_serve = match usable {
        Some(m) => cost_to_serve(cat, rd, m),
        None => Err(match &measured {
            Some(m) if m.names_its_measurement() => elsewhere.clone().unwrap_or_else(|| format!("`{}` is not read", m.file())),
            Some(m) => format!("`{}` does not say how it was measured, so nothing of it is published", m.file()),
            None => format!("no `measurements/{}.yaml`: nothing measured the throughput the cost is divided by", rd.deployment),
        }),
    };
    models
        .into_iter()
        .map(|model| {
            let mut unknown: Vec<String> = Vec::new();
            let mut because: BTreeMap<String, String> = BTreeMap::new();
            let served_by = served_by(cat, rd, model, &mut unknown);
            let capabilities = capabilities(cat, rd, model, usable, &mut unknown);
            let speed = speed(cat, rd, usable, &mut unknown, &mut because);
            let cost = match cat.model(model).and_then(|r| r.get("cost")) {
                Some(c) => c.to_json(),
                None => {
                    unknown.push("cost".to_string());
                    Value::Null
                }
            };
            if let Some(why) = &elsewhere {
                for field in ["capabilities.context-window", "speed.first-words-within"] {
                    if unknown.iter().any(|u| u == field) {
                        because.insert(field.to_string(), why.clone());
                    }
                }
            }
            if let Err(why) = &cost_to_serve {
                unknown.push("cost-to-serve".to_string());
                because.insert("cost-to-serve".to_string(), why.clone());
            }
            unknown.sort();
            PublishedRow {
                model: model.to_string(),
                served_by,
                capabilities,
                speed,
                cost,
                cost_to_serve: cost_to_serve.clone().ok(),
                unknown,
                refusals: refusals.clone(),
                unknown_because: because,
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

/// How one pool reads the tool calls its model writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallReader {
    /// With the reader it names (`speaks.tool-calls`), which its engine lists.
    Reads(String),
    /// It names a reader its engine does not list.
    NotListed(String),
    /// It names none; the readers its engine lists, sorted.
    Off(Vec<String>),
    /// Its engine has no record to ask.
    NoRecord,
}

/// How `p` reads tool calls: what `pact publish` writes in a row and what
/// `pact demand --against` says of the deployment, from one reading.
pub fn call_reader(cat: &Catalogue, rd: &ResolvedDeployment, p: &PoolNode) -> CallReader {
    const READERS: &str = "parsers.tool-calls";
    let named = rd
        .field(&format!("pools.{}.speaks.tool-calls", p.name))
        .and_then(|f| f.value.as_str().map(str::to_string));
    match named {
        Some(r) => match lookup_under(cat, &key_of(p), READERS, &r) {
            Lookup::Listed(_) => CallReader::Reads(r),
            Lookup::NotListed => CallReader::NotListed(r),
            Lookup::NoRecord => CallReader::NoRecord,
        },
        None if cat.engine(&p.engine.name).is_none() => CallReader::NoRecord,
        None => {
            let mut listed: Vec<String> = available(cat, &key_of(p), READERS).into_iter().map(str::to_string).collect();
            listed.sort();
            CallReader::Off(listed)
        }
    }
}

/// The pools the deployment runs that run the work the route answers from,
/// or all it runs when no work is named; by name.
pub fn answering_pools(rd: &ResolvedDeployment) -> Vec<&PoolNode> {
    let all: Vec<&PoolNode> = own_pools(rd).collect();
    let work = rd.route.answers_from.as_deref();
    let these: Vec<&PoolNode> = all.iter().copied().filter(|p| work.is_some_and(|w| p.runs.iter().any(|x| x == w))).collect();
    if these.is_empty() { all } else { these }
}

/// `single` when every pool that answers reads tool calls with a reader its
/// engine lists, `none` when one does not; `None` when a pool names a reader
/// and its engine has no record to ask.
fn tool_calling(cat: &Catalogue, rd: &ResolvedDeployment, model: &str) -> Option<&'static str> {
    let pools = answering(rd, model);
    if pools.is_empty() {
        return None;
    }
    let read: Vec<CallReader> = pools.into_iter().map(|p| call_reader(cat, rd, p)).collect();
    if read.contains(&CallReader::NoRecord) {
        return None;
    }
    Some(if read.iter().all(|r| matches!(r, CallReader::Reads(_))) { "single" } else { "none" })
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

/// `first-words-within`, and beside it the `statistic` it holds at (D12):
/// a figure that does not say for which share of requests it holds keeps
/// no promise, so a measurement that states none leaves `speed.statistic`
/// unknown and says so. Nothing is said of a statistic with no figure.
fn speed(
    cat: &Catalogue,
    rd: &ResolvedDeployment,
    m: Option<&Measured>,
    unknown: &mut Vec<String>,
    because: &mut BTreeMap<String, String>,
) -> Value {
    let mut out = Map::new();
    let first = m.and_then(|m| {
        let (_, typical) = typical_input(cat, rd)?;
        let s = m.input_seconds.as_ref()?.at(typical)?;
        Some((m, m.figure(seconds_text(s))))
    });
    match first {
        Some((m, f)) => {
            out.insert("first-words-within".into(), f);
            match &m.statistic {
                Some(statistic) => {
                    out.insert("statistic".into(), json!(statistic));
                }
                None => {
                    unknown.push("speed.statistic".to_string());
                    because.insert(
                        "speed.statistic".to_string(),
                        format!(
                            "`{}` does not say which share of requests its figures hold for (`statistic:`), so \
                             `first-words-within` keeps no promise",
                            m.file()
                        ),
                    );
                }
            }
        }
        None => unknown.push("speed.first-words-within".to_string()),
    }
    Value::Object(out)
}

/// The members a pool that sleeps when idle wakes with: its `wakes-with:`,
/// else one.
fn wakes_with(rd: &ResolvedDeployment, pool: &str) -> u64 {
    rd.field(&format!("replicas.pools.{pool}.wakes-with"))
        .and_then(|f| f.value.as_u64().or_else(|| f.value.as_str()?.trim().parse::<u64>().ok()))
        .filter(|n| *n >= 1)
        .unwrap_or(1)
}

/// What serving costs the host at the measured load: a report, never a
/// price. A pool at a floor of members is priced at its floor; a pool that
/// sleeps when idle (`at-least: 0`) is priced while it serves — the devices
/// of the members it wakes with on its first assignment group — and costs
/// nothing idle, which is said beside it. `Err` says why it is unknown: no
/// measured throughput, no cluster record, a pool given no devices, a class
/// with no price for the capacity asked for, or two currencies.
fn cost_to_serve(cat: &Catalogue, rd: &ResolvedDeployment, m: &Measured) -> Result<Value, String> {
    let sleeping: Vec<&str> = own_pools(rd)
        .filter(|p| p.replicas.as_ref().and_then(|r| r.at_least) == Some(0))
        .map(|p| p.name.as_str())
        .collect();
    if m.throughput.is_empty() {
        let sleeps = if sleeping.is_empty() {
            String::new()
        } else {
            format!(
                "; {} sleeps when idle and is priced only while serving, which is divided by a throughput nobody measured",
                sleeping.iter().map(|p| format!("pool '{p}'")).collect::<Vec<_>>().join(" and ")
            )
        };
        return Err(format!("`{}` states no `throughput:`, so nothing is divided by{sleeps}", m.file()));
    }
    let cluster = cat.cluster(&rd.cluster.name).ok_or_else(|| format!("no record of the cluster '{}' to price its devices", rd.cluster.name))?;
    let mut devices = Vec::new();
    let mut per_hour = 0.0;
    let mut idle_per_hour = 0.0;
    let mut currency: Option<String> = None;
    for p in own_pools(rd) {
        let at_least = p.replicas.as_ref().and_then(|r| r.at_least);
        let sleeps = at_least == Some(0);
        let floor = at_least.unwrap_or(1).max(0) as u64;
        if p.assignment.is_empty() {
            return Err(format!("pool '{}' is assigned no devices of '{}'", p.name, rd.cluster.name));
        }
        let requests = rd
            .field(&format!("pools.{}.runs-on.devices", p.name))
            .and_then(|f| f.value.as_array().cloned())
            .unwrap_or_default();
        let groups = if sleeps { &p.assignment[..1] } else { &p.assignment[..] };
        for g in groups {
            let members = if sleeps { wakes_with(rd, &p.name) } else { g.members_at_least.map_or(floor, |n| n.max(0) as u64) };
            let count = members * g.devices_per_member;
            let idle = if sleeps { 0 } else { count };
            let quota = requests
                .iter()
                .find(|r| r.get("class").and_then(Value::as_str) == Some(g.class.as_str()))
                .and_then(|r| r.get("quota")?.as_str().map(str::to_string))
                .unwrap_or_else(|| DEFAULT_QUOTA.to_string());
            let written = at(cluster, &format!("devices.{}.price.{quota}.value", g.class))
                .and_then(text_of)
                .ok_or_else(|| format!("'{}' writes no `{quota}` price for the class '{}'", rd.cluster.name, g.class))?;
            let (amount, cur) = money_per_hour(&written)
                .ok_or_else(|| format!("the `{quota}` price of '{}' on '{}' does not read as money an hour", g.class, rd.cluster.name))?;
            if let Some(c) = currency.as_ref().filter(|c| **c != cur) {
                return Err(format!("the devices are priced in {c} and in {cur}, and one is not turned into the other"));
            }
            currency = Some(cur.clone());
            per_hour += amount * count as f64;
            idle_per_hour += amount * idle as f64;
            devices.push(json!({
                "pool": p.name,
                "class": g.class,
                "count": count,
                "quota": quota,
                "each-per-hour": money_text(amount, &cur),
                "per-hour": money_text(amount * count as f64, &cur),
                "priced": if sleeps { "when-serving" } else { "at-floor" },
                "when-idle": idle,
            }));
        }
    }
    let currency = currency.ok_or_else(|| format!("'{}' runs no pool of its own to price", rd.deployment))?;
    let mut per_unit = Map::new();
    let mut per_million = Map::new();
    for (q, rate) in &m.throughput {
        let each = per_hour / (rate * 3600.0);
        per_unit.insert(q.clone(), json!(money_text(each, &currency)));
        per_million.insert(q.clone(), json!(money_text(each * 1e6, &currency)));
    }
    Ok(json!({
        "source": m.file(),
        "at-concurrency": m.concurrency,
        "devices": devices,
        "per-hour": money_text(per_hour, &currency),
        "when-idle-per-hour": money_text(idle_per_hour, &currency),
        "throughput": m.throughput,
        "per-unit": per_unit,
        "per-million": per_million,
        "says": "what serving costs the host at the measured load — a report, never the price callers are charged; \
                 a pool that sleeps when idle is priced while it serves",
    }))
}
