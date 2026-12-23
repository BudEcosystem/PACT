//! **Launch assembly** (docs/102 §4.5, plan §5.1): a pool's arguments,
//! environment and configuration files, from its engine record's `launch:`
//! and `env:` and its resolved settings, with every reference filled in.
//!
//! A value is a reference when it starts with one of the roots of
//! `spec/serving-fit.yaml` `references:` and is written whole — an argument
//! `var:rank`, an environment value `model.name`. Anything else is plain
//! text, written as it stands.
//!
//! | Root | Filled with |
//! |---|---|
//! | `var:<name>` | a launch variable of the closed kernel (`launch-variables:`): a static one as a literal computed from the unit's layout; a dynamic one as the target (or its substrate) supplies it (`supplies:`), and refused, by name, where it supplies none |
//! | `model.name`, `model.<fact>` | the pool's first model, or a fact of its row |
//! | `settings.<neutral>` | the value the pool writes for that setting, in the engine's spelling where known |
//! | `port:<name>` | the number of one of the engine's `ports:` |
//! | `storage:<name>` | where one of the cluster's `storage:` places is |
//! | `parallel.<axis>` | how many ways the pool's unit splits on that axis, 1 where it does not |
//!
//! A pool that runs one kind of work, on an engine that lists more than one,
//! is started with the engine's `launch.runs-only.<kind>` arguments too.
//!
//! **What a launch writes.** A field of the pool is written by the launch
//! only when a value filled in came from it ([`Assembled::wrote`]): an axis
//! by `parallel.<axis>` (or a static variable computed from it), the model by
//! `model.name` when the pool loads one model, the works a pool runs by
//! `runs-only`. Every launch field the launch does not write is in
//! [`Assembled::unwritten`] with why, for the renderer to carry or refuse —
//! never to count as read.
//!
//! Settings reach the engine as their token says (`into:`): a flag and its
//! value appended to the arguments, a variable, a line of a file, or a key
//! inside a flag that takes a document. A setting whose engine spelling is
//! not known is returned in `unspelled`, for the renderer to carry or refuse.

use std::collections::{BTreeMap, BTreeSet};

use pact_doc::Node;
use pact_loader::serving::lock::serving_fit;
use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};
use pact_loader::serving::text_of;
use serde_json::Value;

use crate::contract::Refusal;
use crate::record::TargetRecord;

/// The rule a launch variable a target does not supply is refused under.
pub const NOT_SUPPLIED: &str = "serving/a-launch-variable-the-target-does-not-supply";

/// One launch variable of the closed kernel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchVariable {
    pub name: String,
    /// Computed by the compiler from the unit's layout.
    pub is_static: bool,
}

fn fit_table() -> Option<Node> {
    serving_fit()
}

/// The kernel of launch variables, as `spec/serving-fit.yaml` lists it.
pub fn kernel() -> Vec<LaunchVariable> {
    fit_table()
        .and_then(|t| t.get("launch-variables").and_then(Node::as_list).map(<[Node]>::to_vec))
        .unwrap_or_default()
        .iter()
        .filter_map(|row| {
            Some(LaunchVariable {
                name: row.get("name").and_then(text_of)?,
                is_static: row.get("static").and_then(text_of).as_deref() == Some("yes"),
            })
        })
        .collect()
}

/// The reference roots, as `spec/serving-fit.yaml` lists them.
pub fn roots() -> Vec<String> {
    fit_table()
        .and_then(|t| t.get("references").and_then(Node::as_list).map(<[Node]>::to_vec))
        .unwrap_or_default()
        .iter()
        .filter_map(|row| row.get("root").and_then(text_of))
        .collect()
}

/// A pool's launch, every reference filled in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Assembled {
    /// The first machine's arguments.
    pub leader: Vec<String>,
    /// Every other machine's arguments.
    pub workers: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// `(file, content)`, sorted.
    pub files: Vec<(String, String)>,
    /// Settings whose engine spelling is not known, by neutral name.
    pub unspelled: Vec<String>,
    pub refusals: Vec<Refusal>,
    /// The fields of the pool, below `pools.<p>.`, a value of this launch was
    /// filled from (`unit.parallel.tp`, `models`, `runs`).
    pub wrote: BTreeSet<String>,
    /// The fields of the pool, below `pools.<p>.`, that only a launch could
    /// write and this one does not, with why.
    pub unwritten: BTreeMap<String, String>,
}

impl Assembled {
    /// Why the launch leaves the pool field `rest` (below `pools.<p>.`)
    /// unwritten, when it is one only a launch writes.
    pub fn unwritten(&self, rest: &str) -> Option<&str> {
        self.unwritten.get(rest).map(String::as_str)
    }

    /// Why a field of a work this pool runs (below `work.<w>.`) is left
    /// unwritten: its kind, when the launch does not say which works the pool
    /// runs.
    pub fn work_unwritten(&self, rest: &str) -> Option<&str> {
        if rest == "kind" { self.unwritten("runs") } else { None }
    }
}

/// The fields below `pools.<p>.` that only an engine's launch can write:
/// what is started, with which model, doing which works, laid out how.
pub fn is_launch_field(rest: &str) -> bool {
    matches!(rest, "models" | "runs" | "can-run") || rest.starts_with("unit.parallel.")
}

/// The static launch variables of `pool`, from its unit's layout.
pub fn statics(pool: &PoolNode) -> BTreeMap<String, String> {
    let nodes = pool.unit.pods.max(1);
    let per_node = pool.unit.devices_per_pod.max(1);
    let dp = pool.unit.parallel.get("dp").copied().unwrap_or(1).max(1) as u64;
    let mut out = BTreeMap::new();
    out.insert("nodes".to_string(), nodes.to_string());
    out.insert("devices-per-node".to_string(), per_node.to_string());
    out.insert("world-size".to_string(), (nodes * per_node).to_string());
    out.insert("dp-size".to_string(), dp.to_string());
    out.insert("dp-local".to_string(), (dp / nodes).max(1).to_string());
    out
}

struct Filler<'a> {
    rd: &'a ResolvedDeployment,
    pool: &'a PoolNode,
    record: &'a TargetRecord,
    substrate: Option<&'a TargetRecord>,
    kernel: Vec<LaunchVariable>,
    statics: BTreeMap<String, String>,
    refusals: Vec<Refusal>,
    wrote: BTreeSet<String>,
}

impl Filler<'_> {
    fn fill(&mut self, value: &str) -> String {
        let v = value.trim();
        if let Some(name) = v.strip_prefix("var:") {
            return self.variable(name, value);
        }
        if let Some(axis) = v.strip_prefix("parallel.") {
            return match self.pool.unit.parallel.get(axis) {
                Some(n) => {
                    self.wrote.insert(format!("unit.parallel.{axis}"));
                    n.to_string()
                }
                None => "1".to_string(),
            };
        }
        if let Some(fact) = v.strip_prefix("model.") {
            let model = self.pool.models.first();
            if fact == "name" {
                if self.pool.models.len() == 1 {
                    self.wrote.insert("models".to_string());
                }
                return model.cloned().unwrap_or_default();
            }
            return model
                .and_then(|m| self.rd.models.iter().find(|x| &x.name == m))
                .and_then(|m| m.facts.get(fact).cloned())
                .unwrap_or_else(|| value.to_string());
        }
        if let Some(neutral) = v.strip_prefix("settings.") {
            return self
                .pool
                .engine
                .settings
                .iter()
                .find(|s| s.neutral == neutral)
                .map(|s| s.spelled.clone().unwrap_or_else(|| s.value.clone()))
                .unwrap_or_else(|| value.to_string());
        }
        if let Some(port) = v.strip_prefix("port:") {
            return self
                .pool
                .engine
                .ports
                .iter()
                .find(|p| p.name == port)
                .map_or_else(|| value.to_string(), |p| p.number.to_string());
        }
        if let Some(place) = v.strip_prefix("storage:") {
            return self
                .rd
                .cluster
                .storage
                .iter()
                .find(|s| s.name == place)
                .and_then(|s| s.at.clone())
                .unwrap_or_else(|| value.to_string());
        }
        value.to_string()
    }

    fn variable(&mut self, name: &str, written: &str) -> String {
        let Some(var) = self.kernel.iter().find(|k| k.name == name).cloned() else {
            self.refusals.push(
                Refusal::new(
                    NOT_SUPPLIED,
                    format!("engine '{}' starts its members with `var:{name}`, which is not a launch variable", self.pool.engine.name),
                    "a variable of the closed kernel in `spec/serving-fit.yaml` `launch-variables:`".to_string(),
                    format!("the kernel is {}", self.kernel.iter().map(|k| k.name.as_str()).collect::<Vec<_>>().join(", ")),
                    format!("Write one of the kernel's variables in engines/{}.yaml.", self.pool.engine.name),
                )
                .on(format!("pools.{}.engine", self.pool.name)),
            );
            return written.to_string();
        };
        if var.is_static
            && let Some(v) = self.statics.get(name)
        {
            // What the static variable was computed from.
            let from: &[&str] = match name {
                "nodes" => &["unit.pods"],
                "devices-per-node" => &["unit.devices-per-pod"],
                "world-size" => &["unit.pods", "unit.devices-per-pod"],
                _ => &[],
            };
            self.wrote.extend(from.iter().map(|f| (*f).to_string()));
            if name.starts_with("dp-") && self.pool.unit.parallel.contains_key("dp") {
                self.wrote.insert("unit.parallel.dp".to_string());
            }
            return v.clone();
        }
        let supplied = self
            .record
            .supplies
            .get(name)
            .or_else(|| self.substrate.and_then(|s| s.supplies.get(name)));
        match supplied {
            Some(s) => s.reads_as.clone(),
            None => {
                self.refusals.push(
                    Refusal::new(
                        NOT_SUPPLIED,
                        format!(
                            "engine '{}' of pool '{}' is started with the launch variable '{name}', and {} does not supply it",
                            self.pool.engine.name, self.pool.name, self.record.file
                        ),
                        format!("'{name}' given to every process of a member"),
                        format!(
                            "the variables it supplies are {}",
                            if self.record.supplies.is_empty() {
                                "none".to_string()
                            } else {
                                self.record.supplies.keys().cloned().collect::<Vec<_>>().join(", ")
                            }
                        ),
                        format!(
                            "Render pool '{}' on a target that supplies '{name}', or add it under `supplies:` in {} with where it was read.",
                            self.pool.name, self.record.file
                        ),
                    )
                    .on(format!("pools.{}.engine", self.pool.name)),
                );
                written.to_string()
            }
        }
    }
}

fn set_json(doc: &mut Value, path: &str, value: &str) {
    let mut here = doc;
    for key in path.split('.').filter(|k| !k.is_empty()) {
        if !here.is_object() {
            *here = Value::Object(serde_json::Map::new());
        }
        let Some(map) = here.as_object_mut() else {
            return;
        };
        here = map.entry(key.to_string()).or_insert(Value::Null);
    }
    *here = pact_loader::serving::resolved::settings::json_value(value);
}

/// The launch of `pool` on the target `record` (whose substrate is
/// `substrate`), every reference filled in.
pub fn assemble(rd: &ResolvedDeployment, pool: &PoolNode, record: &TargetRecord, substrate: Option<&TargetRecord>) -> Assembled {
    let mut f = Filler {
        rd,
        pool,
        record,
        substrate,
        kernel: kernel(),
        statics: statics(pool),
        refusals: Vec::new(),
        wrote: BTreeSet::new(),
    };
    let launch = pool.engine.launch.clone().unwrap_or_default();
    let mut leader: Vec<String> = launch.leader.iter().map(|a| f.fill(a)).collect();
    // A unit of one machine has no workers: their arguments are never read,
    // so the variables only they name are never asked of the target.
    let mut workers: Vec<String> = if pool.unit.pods > 1 {
        launch.workers.iter().map(|a| f.fill(a)).collect()
    } else {
        leader.clone()
    };
    let mut unwritten: BTreeMap<String, String> = BTreeMap::new();
    let engine = &pool.engine.name;

    // The works it runs: a pool of one kind of work, on an engine that lists
    // more, is told so by the engine's own `runs-only`.
    let kinds: BTreeSet<&str> = pool.runs.iter().filter_map(|w| rd.work(w).and_then(|x| x.kind.as_deref())).collect();
    match kinds.iter().collect::<Vec<_>>().as_slice() {
        [kind] if pool.engine.work_kinds.len() > 1 => match launch.runs_only.get(**kind) {
            Some(extra) => {
                let extra: Vec<String> = extra.iter().map(|a| f.fill(a)).collect();
                leader.extend(extra.iter().cloned());
                workers.extend(extra);
                f.wrote.insert("runs".to_string());
            }
            None => {
                unwritten.insert(
                    "runs".to_string(),
                    format!(
                        "pool '{}' runs only '{kind}' work, engine '{engine}' runs every kind it lists ({}) unless its launch says otherwise, and engines/{engine}.yaml has no `launch.runs-only.{kind}`",
                        pool.name,
                        pool.engine.work_kinds.join(", ")
                    ),
                );
            }
        },
        _ => {
            f.wrote.insert("runs".to_string());
        }
    }
    if !unwritten.contains_key("runs") {
        f.wrote.insert("can-run".to_string());
    } else if let Some(why) = unwritten.get("runs").cloned() {
        unwritten.insert("can-run".to_string(), why);
    }
    let mut env: BTreeMap<String, String> = pool.engine.env.iter().map(|(k, v)| (k.clone(), f.fill(v))).collect();
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut documents: BTreeMap<String, Value> = BTreeMap::new();
    let mut unspelled = Vec::new();
    for s in &pool.engine.settings {
        let value = s.spelled.clone().unwrap_or_else(|| s.value.clone());
        let value = f.fill(&value);
        let Some(name) = &s.name else {
            unspelled.push(s.neutral.clone());
            continue;
        };
        match s.into.as_deref().unwrap_or("flag") {
            "env" => {
                env.insert(name.clone(), value);
            }
            "file" => {
                let file = s.inside.clone().unwrap_or_else(|| name.clone());
                let line = format!("{}: {value}\n", s.path.clone().unwrap_or_else(|| name.clone()));
                files.entry(file).or_default().push_str(&line);
            }
            "json-path-in" => {
                let flag = s.inside.clone().unwrap_or_else(|| name.clone());
                let doc = documents.entry(flag).or_insert(Value::Object(serde_json::Map::new()));
                set_json(doc, s.path.as_deref().unwrap_or(name), &value);
            }
            _ => {
                for args in [&mut leader, &mut workers] {
                    args.push(name.clone());
                    args.push(value.clone());
                }
            }
        }
    }
    for (flag, doc) in documents {
        let text = pact_loader::serving::resolved::json::canonical(&doc);
        for args in [&mut leader, &mut workers] {
            args.push(flag.clone());
            args.push(text.clone());
        }
    }

    // The model: one, named by `model.name`.
    if !f.wrote.contains("models") {
        let why = if pool.models.len() > 1 {
            format!(
                "pool '{}' loads {} models ({}), and engine '{engine}' is started with one (`model.name` names the first)",
                pool.name,
                pool.models.len(),
                pool.models.join(", ")
            )
        } else {
            format!("the launch of engine '{engine}' names no model (`model.name`)")
        };
        unwritten.insert("models".to_string(), why);
    }
    // The layout: an axis the launch names, or one a member of one device
    // cannot split on.
    let devices = pool.unit.pods.max(1) * pool.unit.devices_per_pod.max(1);
    for (axis, n) in &pool.unit.parallel {
        let path = format!("unit.parallel.{axis}");
        if f.wrote.contains(&path) || (devices == 1 && *n <= 1) {
            f.wrote.insert(path);
            continue;
        }
        unwritten.insert(
            path,
            format!(
                "pool '{}' splits {n} ways on '{axis}', and the launch of engine '{engine}' names no `parallel.{axis}`, so the engine would lay its {devices} device(s) out its own way",
                pool.name
            ),
        );
    }
    unwritten.retain(|k, _| !f.wrote.contains(k));
    Assembled {
        leader,
        workers,
        env,
        files: files.into_iter().collect(),
        unspelled,
        refusals: {
            let mut r = f.refusals;
            r.dedup();
            r
        },
        wrote: f.wrote,
        unwritten,
    }
}
