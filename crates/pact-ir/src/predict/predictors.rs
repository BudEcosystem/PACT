//! The two named predictors (D9; docs/101 §11 phase 5, §10 price 2; plan
//! §4.5). Owner: slice S5.
//!
//! Each is a row of `spec/serving-ir.yaml` `predictors:` — its name,
//! version, fidelity and the inputs it reads — and a method here, found by
//! the closed list [`super::METHODS`]. A predictor reads only the inputs its
//! row names; when one of them is unknown it says so (`low` and `high`
//! unknown, with why), and never fills the gap with a guess.
//!
//! | Predictor | Predicts | How |
//! |---|---|---|
//! | `measured-elsewhere@1` | `first-reply-within`, `per-word-under` | the measurement of ANOTHER deployment with the same model, engine, device class and packages, read at the subject's prompts as the binding reads a measured row (`first = input-seconds(p95) + 1 / output-per-second(p95)`, `per-word = 1 / output-per-second(largest)`), copied as `low = high`; never past the longest input measured |
//! | `memory-bandwidth-bound@1` | `per-word-under` | a floor: each token reads every weight once, so it takes at least the weights' bytes (`model.requires.memory`) ÷ (the class's recorded `memory-bandwidth` × the layout's `tp`); `high` unknown. Only of a pool that streams tokens; the slowest such pool |
//!
//! Every prediction names `<predictor>@<version>` and the row's fidelity, is
//! in seconds, and is never a figure: nothing here writes a row, a
//! measurement or a binding.

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::capability::{Key, Lookup, lookup_under};
use pact_loader::serving::{Catalogue, at, text_of, words};
use serde_json::Value;

use super::{Prompts, SECONDS, Said, Subject, PoolSubject};
use crate::ir::{self, Ir, PredictorRow};
use crate::optimise::{Prediction, Term};

/// The words a latency prediction is made for, as a promise writes them.
const FIRST_REPLY: &str = "first-reply-within";
const PER_WORD: &str = "per-word-under";

/// A method this build has for a row of the predictors' table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Method {
    MeasuredElsewhere,
    MemoryBandwidthBound,
}

impl Method {
    pub const ALL: [Method; 2] = [Method::MeasuredElsewhere, Method::MemoryBandwidthBound];

    /// `<name>@<version>`, the entry of [`super::METHODS`] it is.
    pub fn model(self) -> &'static str {
        super::METHODS[self as usize]
    }

    /// The method of a table row: the entry of the closed list that is the
    /// row's `<name>@<version>`. `None` for a row this build has no method
    /// for (it then predicts nothing).
    pub fn of(row: &PredictorRow) -> Option<Method> {
        let model = row.model();
        Method::ALL.into_iter().find(|m| m.model() == model)
    }
}

/// What every predictor of the table says of `subject`, for `terms` (every
/// term when `terms` is empty), sorted by term, then model.
pub fn say(cat: &Catalogue, subject: &Subject, terms: &[Term]) -> Vec<Said> {
    let mut out = Vec::new();
    for row in ir::predictors() {
        match Method::of(&row) {
            Some(Method::MeasuredElsewhere) => out.extend(measured_elsewhere(cat, subject, &row)),
            Some(Method::MemoryBandwidthBound) => out.extend(bandwidth_bound(cat, subject, &row)),
            None => {}
        }
    }
    out.retain(|s| terms.is_empty() || terms.iter().any(|t| t.word() == s.prediction.term));
    out.sort_by(|a, b| (&a.prediction.term, &a.prediction.model).cmp(&(&b.prediction.term, &b.prediction.model)));
    out
}

pub(super) fn predict(cat: &Catalogue, ir: &Ir, terms: &[Term]) -> Vec<Prediction> {
    match subject_of_ir(cat, ir) {
        Some(subject) => say(cat, &subject, terms).into_iter().map(|s| s.prediction).collect(),
        None => Vec::new(),
    }
}

/// Term by term and model by model, `after` less `before`; a side either
/// IR does not predict, or predicts as unknown, is unknown in the delta.
pub(super) fn delta(before: &Ir, after: &Ir, cat: &Catalogue, terms: &[Term]) -> Vec<Prediction> {
    let index = |ps: Vec<Prediction>| -> BTreeMap<(String, String), Prediction> {
        ps.into_iter().map(|p| ((p.term.clone(), p.model.clone()), p)).collect()
    };
    let was = index(predict(cat, before, terms));
    let now = index(predict(cat, after, terms));
    let mut keys: Vec<&(String, String)> = was.keys().chain(now.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .map(|key| {
            let (b, a) = (was.get(key), now.get(key));
            let diff = |f: fn(&Prediction) -> Option<f64>| match (b.and_then(f), a.and_then(f)) {
                (Some(x), Some(y)) => Some(y - x),
                _ => None,
            };
            let any = a.or(b).expect("a key of one side");
            Prediction {
                term: key.0.clone(),
                low: diff(|p| p.low),
                high: diff(|p| p.high),
                unit: any.unit.clone(),
                model: key.1.clone(),
                fidelity: any.fidelity.clone(),
            }
        })
        .collect()
}

// ─────────────────────────────────────────────────────────── the subject

pub(super) fn prompts_of_demand(demand: &pact_control::demand::Demand) -> Option<Prompts> {
    let shapes = &demand.requests;
    if shapes.is_empty() {
        return None;
    }
    let p95 = shapes.iter().map(|r| r.input.p95.max(r.input.typical)).fold(0.0, f64::max);
    let largest = shapes.iter().map(|r| r.input.at_most.max(r.input.p95)).fold(0.0, f64::max);
    (p95 > 0.0).then_some(Prompts { p95, largest: largest.max(p95) })
}

/// The prompts a deployment's own `expects.requests` say: the largest
/// typical prompt and the largest at-most, in text tokens.
fn prompts_of_deployment(node: &Node) -> Option<Prompts> {
    let mut p95: f64 = 0.0;
    let mut largest: f64 = 0.0;
    for r in at(node, "expects.requests").and_then(Node::as_list).into_iter().flatten() {
        let read = |k: &str| at(r, &format!("in.text-tokens.{k}")).and_then(text_of).and_then(|t| t.parse::<f64>().ok());
        if let Some(t) = read("typical") {
            p95 = p95.max(t);
        }
        if let Some(m) = read("at-most") {
            largest = largest.max(m);
        }
    }
    (p95 > 0.0).then_some(Prompts { p95, largest: largest.max(p95) })
}

pub(super) fn subject_of(cat: &Catalogue, name: &str, node: &Node, prompts: Option<Prompts>) -> Subject {
    let mut packages: Vec<String> = node
        .get("uses")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(|u| Some(format!("{}@{}", u.get("package").and_then(text_of)?, u.get("version").and_then(text_of)?)))
        .collect();
    packages.sort();
    packages.dedup();
    let mut pools = Vec::new();
    for (pool_name, entry) in node.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let pool = &entry.node;
        if pool.get("outside").and_then(text_of).as_deref() == Some("yes") {
            continue;
        }
        pools.push(PoolSubject {
            name: pool_name.clone(),
            engine: pool.get("engine").and_then(text_of).unwrap_or_default(),
            models: words(pool.get("models")),
            class: class_of(pool),
            layout: at(pool, "unit.parallel")
                .and_then(Node::as_map)
                .into_iter()
                .flatten()
                .filter_map(|(axis, e)| Some((axis.clone(), text_of(&e.node)?.parse().ok()?)))
                .collect(),
            streams: streams(cat, node, pool),
        });
    }
    pools.sort_by(|a, b| a.name.cmp(&b.name));
    Subject {
        deployment: name.to_string(),
        cluster: node.get("cluster").and_then(text_of).unwrap_or_default(),
        packages,
        pools,
        prompts,
    }
}

fn class_of(pool: &Node) -> Option<String> {
    at(pool, "runs-on.devices")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .find_map(|d| d.get("class").and_then(text_of))
}

/// Whether the pool runs a work whose kind its engine's record (with its
/// plugins, under the pool's capability key) says streams tokens.
fn streams(cat: &Catalogue, deployment: &Node, pool: &Node) -> bool {
    let key = Key::of_pool(pool);
    words(pool.get("runs")).iter().any(|work| {
        let Some(kind) = at(deployment, &format!("work.{work}.kind")).and_then(text_of) else {
            return false;
        };
        match lookup_under(cat, &key, "work-kinds", &kind) {
            Lookup::Listed(token) => token.node.get("streams").and_then(text_of).as_deref() == Some("tokens"),
            Lookup::NotListed | Lookup::NoRecord => false,
        }
    })
}

/// An attribute of an IR node at a dotted path: the longest prefix of the
/// path that is a key, then down through the value.
fn attr_at<'a>(attrs: &'a BTreeMap<String, Value>, path: &str) -> Option<&'a Value> {
    let segments: Vec<&str> = path.split('.').collect();
    (1..=segments.len()).rev().find_map(|take| {
        let mut v = attrs.get(&segments[..take].join("."))?;
        for s in &segments[take..] {
            v = v.get(s)?;
        }
        Some(v)
    })
}

fn value_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// How many ways an IR node's attributes split it on each axis: the map
/// `parallel` (or `unit.parallel`), or a key of its own for one axis.
fn axes_of(attrs: &BTreeMap<String, Value>) -> BTreeMap<String, i64> {
    let ways = |v: &Value| value_text(v).and_then(|t| t.parse::<i64>().ok());
    let mut out = BTreeMap::new();
    for root in ["unit.parallel", "parallel"] {
        if let Some(Value::Object(m)) = attr_at(attrs, root) {
            out.extend(m.iter().filter_map(|(a, v)| Some((a.clone(), ways(v)?))));
        }
        let own = format!("{root}.");
        out.extend(attrs.iter().filter_map(|(k, v)| Some((k.strip_prefix(&own)?.to_string(), ways(v)?))));
    }
    out
}

/// The axes `engine` (with its plugins) splits each layer of a model on, by
/// name: those its record says `occupies: multiplies` devices and exchanges
/// by `collective: all-reduce`, whatever they are called. Devices added on
/// one read a share of the weights each; on any other they do not shorten a
/// token's reading of them.
pub(crate) fn layer_axes(cat: &Catalogue, engine: &str) -> Vec<String> {
    let key = Key::engine(engine);
    let mut named: Vec<String> = pact_loader::serving::capability::available(cat, &key, "parallel-axes")
        .into_iter()
        .filter(|name| match lookup_under(cat, &key, "parallel-axes", name) {
            Lookup::Listed(t) => {
                let says = |k: &str, v: &str| t.node.get(k).and_then(text_of).as_deref() == Some(v);
                says("occupies", "multiplies") && says("collective", "all-reduce")
            }
            Lookup::NotListed | Lookup::NoRecord => false,
        })
        .map(str::to_string)
        .collect();
    named.sort();
    named
}

pub(super) fn subject_of_ir(cat: &Catalogue, ir: &Ir) -> Option<Subject> {
    let d = ir.deployment.as_str();
    let node = cat.deployment(d);
    let mut subject = match node {
        Some(n) => subject_of(cat, d, n, prompts_of_deployment(n)),
        None => Subject {
            deployment: d.to_string(),
            cluster: String::new(),
            packages: Vec::new(),
            pools: Vec::new(),
            prompts: None,
        },
    };
    // The ops a pool and its unit are, read from the table, never spelled.
    let pool_op = ir::spec_row("pools.p").and_then(|r| r.op);
    let unit_op = ir::spec_row("pools.p.unit").and_then(|r| r.op);
    let prefix = format!("{d}#pool/");
    let mut nodes: Vec<&crate::ir::Node> = ir
        .nodes
        .iter()
        .filter(|n| n.id.starts_with(&prefix) && (Some(&n.op) == pool_op.as_ref() || Some(&n.op) == unit_op.as_ref()))
        .collect();
    // The pool's own node first, then what is below it.
    nodes.sort_by(|a, b| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)));
    let mut said = false;
    for n in nodes {
        let rest = &n.id[prefix.len()..];
        let pool_name = rest.split('/').next().unwrap_or(rest).to_string();
        let pool = match subject.pools.iter_mut().position(|p| p.name == pool_name) {
            Some(i) => &mut subject.pools[i],
            None => {
                subject.pools.push(PoolSubject {
                    name: pool_name.clone(),
                    engine: String::new(),
                    models: Vec::new(),
                    class: None,
                    layout: BTreeMap::new(),
                    streams: false,
                });
                subject.pools.last_mut().expect("just pushed")
            }
        };
        if let Some(e) = attr_at(&n.attrs, "engine").and_then(value_text) {
            pool.engine = e;
            said = true;
        }
        if let Some(Value::Array(ms)) = attr_at(&n.attrs, "models") {
            pool.models = ms.iter().filter_map(value_text).collect();
            said = true;
        }
        if let Some(Value::Array(ds)) = attr_at(&n.attrs, "runs-on.devices")
            && let Some(c) = ds.iter().find_map(|d| d.get("class").and_then(value_text))
        {
            pool.class = Some(c);
            said = true;
        }
        for (axis, ways) in axes_of(&n.attrs) {
            pool.layout.insert(axis, ways);
            said = true;
        }
    }
    subject.pools.sort_by(|a, b| a.name.cmp(&b.name));
    (node.is_some() || said).then_some(subject)
}

// ─────────────────────────────────────────────────────────── the predictors

fn prediction(row: &PredictorRow, word: &str, low: Option<f64>, high: Option<f64>) -> Prediction {
    Prediction {
        term: Term::Latency(word.to_string()).word(),
        low,
        high,
        unit: SECONDS.to_string(),
        model: row.model(),
        fidelity: row.fidelity.clone(),
    }
}

fn unknown(row: &PredictorRow, word: &str, why: String) -> Said {
    Said {
        prediction: prediction(row, word, None, None),
        from: None,
        why: Some(why),
    }
}

/// `measured-elsewhere@1`: another deployment's measurement, copied.
fn measured_elsewhere(cat: &Catalogue, subject: &Subject, row: &PredictorRow) -> Vec<Said> {
    let words = [FIRST_REPLY, PER_WORD];
    let all_unknown = |why: String| words.iter().map(|w| unknown(row, w, why.clone())).collect::<Vec<_>>();
    let Some(prompts) = subject.prompts else {
        return all_unknown("the demand measured no request, so there is no prompt length to read a measurement at".to_string());
    };
    let what = format!(
        "{} on {} ({}) with {}",
        listed(&subject.models()),
        listed(&subject.engines()),
        listed(&subject.classes()),
        listed(&subject.packages)
    );
    let mut names: Vec<&String> = cat.measurements().map(|m| m.keys().collect()).unwrap_or_default();
    names.sort();
    let found = names.into_iter().find(|name| {
        name.as_str() != subject.deployment
            && cat.deployment(name).is_some_and(|node| {
                let other = subject_of(cat, name, node, None);
                other.models() == subject.models()
                    && other.engines() == subject.engines()
                    && other.classes() == subject.classes()
                    && other.packages == subject.packages
            })
    });
    let Some(name) = found else {
        return all_unknown(format!("no other deployment of {what} was measured"));
    };
    let Some(m) = cat.measurement(name) else {
        return all_unknown(format!("no other deployment of {what} was measured"));
    };
    let file = format!("measurements/{name}.yaml");
    let harness = at(m, "provenance.harness").and_then(text_of).filter(|h| !h.is_empty());
    let samples = at(m, "provenance.sample-size").and_then(text_of);
    let (Some(harness), Some(samples)) = (harness, samples) else {
        return all_unknown(format!("`{file}` names no harness or sample size, so nothing of it is copied"));
    };
    let statistic = m.get("statistic").and_then(text_of).unwrap_or_else(|| "no stated statistic".to_string());
    let input = pact_control::figures::curve::Curve::read(m.get("input-seconds"));
    let output = pact_control::figures::curve::Curve::read(m.get("output-per-second"));
    let from = format!(
        "copied from `{file}` ({statistic}, {samples} samples, {harness}), measured on '{name}', read at the demand's prompts \
         ({} tokens, {} at most)",
        tokens(prompts.p95),
        tokens(prompts.largest)
    );
    let positive = |v: f64| (v > 0.0 && v.is_finite()).then_some(v);
    let first = input
        .as_ref()
        .zip(output.as_ref())
        .and_then(|(i, o)| Some(i.at(prompts.p95)? + 1.0 / positive(o.at(prompts.p95)?)?));
    let per_word = output.as_ref().and_then(|o| o.at(prompts.largest)).and_then(positive).map(|r| 1.0 / r);
    let past = |curve: Option<&pact_control::figures::curve::Curve>, field: &str| match curve {
        None => format!("`{file}` has no `{field}:`"),
        Some(c) => format!("the demand's prompts run past the longest input `{file}` measured ({} tokens)", tokens(c.top())),
    };
    let mut out = Vec::new();
    for (word, value, why) in [
        (FIRST_REPLY, first, past(input.as_ref().filter(|_| output.is_some()), "input-seconds")),
        (PER_WORD, per_word, past(output.as_ref(), "output-per-second")),
    ] {
        out.push(match value {
            Some(v) => Said {
                prediction: prediction(row, word, Some(v), Some(v)),
                from: Some(from.clone()),
                why: None,
            },
            None => unknown(row, word, why),
        });
    }
    out
}

/// `memory-bandwidth-bound@1`: a floor on the time between words.
fn bandwidth_bound(cat: &Catalogue, subject: &Subject, row: &PredictorRow) -> Vec<Said> {
    let streaming: Vec<&PoolSubject> = subject.pools.iter().filter(|p| p.streams).collect();
    if streaming.is_empty() {
        // No pool streams tokens: there is no time between words to bound.
        return Vec::new();
    }
    let mut slowest: Option<(f64, String)> = None;
    for pool in streaming {
        let mut weights: u64 = 0;
        if pool.models.is_empty() {
            return vec![unknown(row, PER_WORD, format!("pool '{}' loads no model", pool.name))];
        }
        for model in &pool.models {
            let written = cat.model(model).and_then(|r| at(r, "requires.memory.value")).and_then(text_of);
            match written.as_deref().and_then(pact_loader::hardware::bytes) {
                Some(b) => weights = weights.saturating_add(b),
                None => {
                    return vec![unknown(
                        row,
                        PER_WORD,
                        format!("the row '{model}' records no `requires.memory` that reads, so its weights' bytes are unknown"),
                    )];
                }
            }
        }
        let Some(class) = &pool.class else {
            return vec![unknown(row, PER_WORD, format!("pool '{}' asks for no device class", pool.name))];
        };
        let written = cat
            .cluster(&subject.cluster)
            .and_then(|c| at(c, &format!("devices.{class}.memory-bandwidth.value")))
            .and_then(text_of);
        let Some(bandwidth) = written.as_deref().and_then(pact_loader::serving::exposure::bytes_per_second).filter(|b| *b > 0.0) else {
            return vec![unknown(
                row,
                PER_WORD,
                format!("the class '{class}' of '{}' records no `memory-bandwidth` that reads", subject.cluster),
            )];
        };
        let split: Vec<(String, i64)> = layer_axes(cat, &pool.engine)
            .into_iter()
            .filter_map(|a| Some((a.clone(), (*pool.layout.get(&a)?).max(1))))
            .collect();
        let ways: f64 = split.iter().map(|(_, n)| *n as f64).product();
        let floor = weights as f64 / (bandwidth * ways);
        let over = if split.is_empty() {
            "one device".to_string()
        } else {
            split.iter().map(|(a, n)| format!("{a} {n}")).collect::<Vec<_>>().join(" × ")
        };
        let from = format!(
            "pool '{}': the weights' {} ÷ ({} of '{class}' × {over}); a floor, so it says no high",
            pool.name,
            pact_loader::hardware::shown(weights),
            written.unwrap_or_default()
        );
        if slowest.as_ref().is_none_or(|(s, _)| floor > *s) {
            slowest = Some((floor, from));
        }
    }
    let (floor, from) = slowest.expect("at least one streaming pool");
    vec![Said {
        prediction: prediction(row, PER_WORD, Some(floor), None),
        from: Some(from),
        why: None,
    }]
}

fn listed(items: &[String]) -> String {
    if items.is_empty() {
        return "nothing".to_string();
    }
    items.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(", ")
}

fn tokens(n: f64) -> String {
    format!("{}", n.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The closed list and its method enum agree, entry for entry.
    #[test]
    fn every_method_is_one_entry_of_the_closed_list() {
        assert_eq!(Method::ALL.len(), super::super::METHODS.len());
        for m in Method::ALL {
            assert_eq!(super::super::METHODS[m as usize], m.model());
        }
    }

    /// Mutation, measured: reading the attribute's whole key only (no
    /// descent) fails the second assertion.
    #[test]
    fn an_attribute_is_found_by_its_longest_key_then_down() {
        let mut attrs = BTreeMap::new();
        attrs.insert("parallel".to_string(), serde_json::json!({"tp": 4}));
        attrs.insert("runs-on.devices".to_string(), serde_json::json!([{"class": "c"}]));
        assert_eq!(attr_at(&attrs, "runs-on.devices"), Some(&serde_json::json!([{"class": "c"}])));
        assert_eq!(attr_at(&attrs, "parallel.tp"), Some(&serde_json::json!(4)));
        assert_eq!(attr_at(&attrs, "engine"), None);
    }
}
