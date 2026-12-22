//! **One side of a change, as the gate reads it**: a revision's compiled
//! output (`pact compile`'s JSON — the stored output of a running revision,
//! or the target's own [`ResolvedDeployment::to_json`]), reduced to what can
//! change an answer: each work's derived class, each pool's models, number
//! formats and numerics, the packages used, the fallbacks callers may be
//! sent to, and the models reachable with what chooses among them.
//!
//! Both sides are read from the same JSON by the same code, so a running
//! revision and the target are compared one way.
//!
//! Owner: slice S9.
//!
//! [`ResolvedDeployment::to_json`]: pact_loader::serving::resolved::ResolvedDeployment::to_json

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::answers::AnswerClass;
use serde_json::{Value, json};

/// One work: its derived class, the model it names, the pools that run it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkSide {
    pub class: String,
    pub model: Option<String>,
    pub pools: Vec<String>,
}

/// One pool: what it loads, and what decides its numerics.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PoolSide {
    pub models: Vec<String>,
    /// Adapter name → the model row whose weights it loads
    /// (`adapters.loaded.<name>.model`): a name a caller calls that answers
    /// with other weights is another model answering.
    pub adapters: BTreeMap<String, String>,
    pub runs: Vec<String>,
    /// `weights`, `kv`, `activations`, `parts.<p>` → number format; empty for
    /// the checkpoint's own.
    pub precision: BTreeMap<String, String>,
    /// Each model it loads → the number format its row says its checkpoint
    /// is in, where the row says.
    pub checkpoints: BTreeMap<String, String>,
    /// The engine, its build and platform, the device class and connector
    /// of the capability key, the layout, the device classes it is assigned
    /// to, and the settings it writes (neutral name → value): what decides
    /// the order of its arithmetic.
    pub numerics: Value,
}

/// One revision, reduced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Side {
    /// Its label (`r1`) or digest, for messages.
    pub short: String,
    pub works: BTreeMap<String, WorkSide>,
    pub pools: BTreeMap<String, PoolSide>,
    /// `name@version` of each package it uses.
    pub packages: BTreeSet<String>,
    /// Caller class → the models it falls back to, in order.
    pub fallbacks: BTreeMap<String, Vec<String>>,
    /// What chooses among the models: each work's models, the route's steps
    /// and how likely each is, the scorers, and each caller class's
    /// fallbacks with when and after how many failures.
    pub condition: Value,
    /// Path → value of the fields table.
    pub fields: BTreeMap<String, Value>,
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect()
}

fn s(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_string)
}

impl Side {
    /// The side `compiled` (`pact compile`'s JSON) stands for.
    pub fn of(compiled: &Value, short: &str) -> Side {
        let fields: BTreeMap<String, Value> = compiled
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some((
                    f.get("path")?.as_str()?.to_string(),
                    f.get("value").cloned().unwrap_or(Value::Null),
                ))
            })
            .collect();
        let works: BTreeMap<String, WorkSide> = compiled
            .get("works")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|w| {
                Some((
                    w.get("name")?.as_str()?.to_string(),
                    WorkSide {
                        class: s(w.get("answers")).unwrap_or_default(),
                        model: s(w.get("model")),
                        pools: strs(w.get("pools")),
                    },
                ))
            })
            .collect();
        let pools: BTreeMap<String, PoolSide> = compiled
            .get("pools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let name = p.get("name")?.as_str()?.to_string();
                let engine = p.get("engine").cloned().unwrap_or(Value::Null);
                let mut classes: Vec<String> = p
                    .get("assignment")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|a| s(a.get("class")))
                    .collect();
                classes.sort();
                classes.dedup();
                let settings: BTreeMap<String, Value> = engine
                    .get("settings")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|st| Some((s(st.get("neutral"))?, st.get("value").cloned().unwrap_or(Value::Null))))
                    .collect();
                let numerics = json!({
                    "engine": engine.get("name"),
                    "key": engine.get("key"),
                    "plugins": engine.get("plugins"),
                    "unit": p.get("unit").map(|u| json!({"parallel": u.get("parallel"), "members": u.get("members")})),
                    "classes": classes,
                    "settings": settings,
                });
                let precision = precision_of(&fields, &name);
                let adapters = adapters_of(&fields, &name);
                let models = strs(p.get("models"));
                let checkpoints = compiled
                    .get("models")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|m| Some((s(m.get("name"))?, s(m.get("checkpoint-precision"))?)))
                    .filter(|(m, _)| models.contains(m))
                    .collect();
                Some((
                    name,
                    PoolSide {
                        models,
                        checkpoints,
                        adapters,
                        runs: strs(p.get("runs")),
                        precision,
                        numerics,
                    },
                ))
            })
            .collect();
        let packages = compiled
            .get("packages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| Some(format!("{}@{}", s(p.get("name"))?, s(p.get("version"))?)))
            .collect();
        let fallbacks = callers(&fields, "falls-back-to")
            .into_iter()
            .map(|(c, v)| (c, strs(Some(&v))))
            .collect();
        let route = compiled.get("route").cloned().unwrap_or(Value::Null);
        let steps: Vec<Value> = route
            .get("steps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|st| json!([st.get("from"), st.get("to"), st.get("likely")]))
            .collect();
        let choosers: Vec<Value> = route
            .get("choosers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|c| json!([c.get("scorer"), c.get("weight"), c.get("at")]))
            .collect();
        let mut side = Side {
            short: short.to_string(),
            works,
            pools,
            packages,
            fallbacks,
            condition: Value::Null,
            fields,
        };
        let models_of: BTreeMap<String, Vec<String>> = side
            .works
            .keys()
            .map(|w| (w.clone(), side.models_of_work(w)))
            .collect();
        let mut by_caller: BTreeMap<String, Value> = BTreeMap::new();
        for (c, to) in &side.fallbacks {
            // Every leaf under `falls-back-when` and `breaks-after`: what
            // decides when the fallback answers.
            let when: BTreeMap<&String, &Value> = side
                .fields
                .iter()
                .filter(|(path, _)| {
                    ["falls-back-when", "breaks-after"].iter().any(|leaf| {
                        let at = format!("callers.{c}.{leaf}");
                        *path == &at || path.starts_with(&format!("{at}."))
                    })
                })
                .collect();
            by_caller.insert(c.clone(), json!({"to": to, "when": when}));
        }
        side.condition = json!({
            "works": models_of,
            "starts-at": route.get("starts-at"),
            "answers-from": route.get("answers-from"),
            "steps": steps,
            "choosers": choosers,
            "fallbacks": by_caller,
        });
        side
    }

    /// The models a work runs: the model it names, else those of the pools
    /// that run it.
    pub fn models_of_work(&self, work: &str) -> Vec<String> {
        let Some(w) = self.works.get(work) else {
            return Vec::new();
        };
        if let Some(m) = &w.model {
            return vec![m.clone()];
        }
        let set: BTreeSet<String> = w
            .pools
            .iter()
            .filter_map(|p| self.pools.get(p))
            .flat_map(|p| p.models.iter().cloned())
            .collect();
        set.into_iter().collect()
    }

    /// The models a caller may be answered by: those of every work on the
    /// route and of every pool that runs one, and every fallback.
    pub fn reachable(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self
            .works
            .keys()
            .flat_map(|w| self.models_of_work(w))
            .collect();
        for p in self.pools.values().filter(|p| !p.runs.is_empty()) {
            out.extend(p.models.iter().cloned());
            out.extend(p.adapters.values().cloned());
        }
        for to in self.fallbacks.values() {
            out.extend(to.iter().cloned());
        }
        out
    }

    /// Every fallback model, once.
    pub fn fallback_models(&self) -> BTreeSet<String> {
        self.fallbacks.values().flatten().cloned().collect()
    }

    /// The class of each work, read.
    pub fn class(&self, work: &str) -> Option<AnswerClass> {
        self.works
            .get(work)
            .and_then(|w| AnswerClass::from_word(&w.class))
    }

    /// The worst class of any work: what the deployment as a whole answers
    /// at.
    pub fn worst(&self) -> Option<AnswerClass> {
        self.works
            .keys()
            .filter_map(|w| self.class(w))
            .reduce(AnswerClass::meet)
    }
}

/// `pools.<pool>.precision.<what>` → format, read off the fields table; the
/// `checkpoint` the table writes for a pool that names none is no entry.
fn precision_of(fields: &BTreeMap<String, Value>, pool: &str) -> BTreeMap<String, String> {
    let prefix = format!("pools.{pool}.precision.");
    fields
        .iter()
        .filter_map(|(path, v)| {
            Some((
                path.strip_prefix(&prefix)?.to_string(),
                v.as_str()?.to_string(),
            ))
        })
        .collect()
}

/// `pools.<pool>.adapters.loaded.<name>.model` → adapter name → model, read
/// off the fields table.
fn adapters_of(fields: &BTreeMap<String, Value>, pool: &str) -> BTreeMap<String, String> {
    let prefix = format!("pools.{pool}.adapters.loaded.");
    let mut out = BTreeMap::new();
    for (path, v) in fields {
        let Some(rest) = path.strip_prefix(&prefix) else {
            continue;
        };
        if let Some(name) = rest.strip_suffix(".model")
            && !name.contains('.')
            && let Some(m) = v.as_str()
        {
            out.insert(name.to_string(), m.to_string());
        } else if !rest.contains('.')
            && let Some(m) = v.get("model").and_then(Value::as_str)
        {
            out.insert(rest.to_string(), m.to_string());
        }
    }
    if let Some(Value::Object(loaded)) = fields.get(&format!("pools.{pool}.adapters.loaded")) {
        for (name, a) in loaded {
            if let Some(m) = a.get("model").and_then(Value::as_str) {
                out.insert(name.clone(), m.to_string());
            }
        }
    }
    out
}

/// `callers.<class>.<leaf>` → value, by caller class.
fn callers(fields: &BTreeMap<String, Value>, leaf: &str) -> BTreeMap<String, Value> {
    let suffix = format!(".{leaf}");
    fields
        .iter()
        .filter_map(|(path, v)| {
            Some((
                path.strip_prefix("callers.")?
                    .strip_suffix(&suffix)?
                    .to_string(),
                v.clone(),
            ))
        })
        .filter(|(c, _)| !c.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn compiled(works: Value, pools: Value, fields: Value) -> Value {
        json!({"works": works, "pools": pools, "fields": fields, "packages": [], "route": {"steps": [], "choosers": []}})
    }

    /// Mutation measured: reading precision from a pool's engine flags, or
    /// leaving fallbacks out of what is reachable, fails this.
    #[test]
    fn a_side_reads_classes_models_precision_and_fallbacks() {
        let c = compiled(
            json!([{"name": "a", "answers": "approximate", "model": null, "pools": ["p"]},
                   {"name": "b", "answers": "exact", "model": "m2", "pools": ["p"]}]),
            json!([{"name": "p", "models": ["m1"], "runs": ["a", "b"], "engine": {"name": "e", "key": {"build": "1"}, "settings": []}, "unit": {}, "assignment": [{"class": "c1"}]}]),
            json!([{"path": "pools.p.precision.weights", "value": "fp8"},
                   {"path": "callers.premium.falls-back-to", "value": ["m3"]}]),
        );
        let side = Side::of(&c, "r1");
        assert_eq!(side.worst(), Some(AnswerClass::Approximate));
        assert_eq!(
            side.pools["p"].precision,
            [("weights".to_string(), "fp8".to_string())].into()
        );
        assert_eq!(
            side.reachable(),
            ["m1", "m2", "m3"].map(String::from).into()
        );
        assert_eq!(side.models_of_work("a"), vec!["m1".to_string()]);
        assert_eq!(side.fallback_models(), ["m3".to_string()].into());
    }
}
