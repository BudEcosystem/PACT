//! **Which graphs**: the pools of a deployment grouped into Dynamo graphs,
//! and each pool's component type.
//!
//! A graph has one backend for every worker in it
//! (`spellings.engines.<engine>.backend-framework`). In native mode every
//! pool goes into one graph, so their engines must spell the same backend;
//! in staged mode each backend is a graph of its own. A pool's component
//! type is its kind of work's (`spellings.work-kinds.<kind>.component-type`),
//! or the aggregate type when it runs several; in staged mode a pool whose
//! route steps leave its graph takes the aggregate type, since its graph
//! answers whole requests for the walker. Work handed between pools more
//! often than once per request cannot leave a component, so between two
//! pools it must stay inside one graph and, in a graph, between two
//! components it must be per request.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::ResolvedDeployment;

use crate::contract::{Mode, Refusal};
use crate::names::object_name;
use crate::record::{CANNOT_CARRY, TargetRecord};

/// The catalogue name the record spells a pool running several kinds of
/// work under (`spellings.work-kinds.aggregate`).
pub const AGGREGATE: &str = "aggregate";

/// Cadences at which a step between two components may hand on: once per
/// request, or less often.
pub const PER_REQUEST: [&str; 3] = ["session", "turn", "request"];

/// One graph to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    /// The object's name.
    pub name: String,
    /// The backend its workers spell, when they spell one.
    pub framework: Option<String>,
    /// Its pools, sorted.
    pub pools: Vec<String>,
}

/// What each pool of a deployment becomes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub graphs: Vec<Graph>,
    /// pool → its graph's index.
    pub graph_of: BTreeMap<String, usize>,
    /// pool → its component type.
    pub types: BTreeMap<String, String>,
    /// Every route step between pools of two graphs: `(from work, to work)`.
    pub crossing_steps: BTreeSet<(String, String)>,
    /// Pools no graph holds (staged: their engine spells no backend); a
    /// refusal names each whole pool.
    pub unplaced: Vec<String>,
    pub refusals: Vec<Refusal>,
}

impl Plan {
    /// Whether pools `a` and `b` are in one graph.
    pub fn together(&self, a: &str, b: &str) -> bool {
        matches!((self.graph_of.get(a), self.graph_of.get(b)), (Some(x), Some(y)) if x == y)
    }
}

fn names(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    match quoted.len() {
        0 => "none".to_string(),
        1 => quoted[0].clone(),
        n => format!("{} and {}", quoted[..n - 1].join(", "), quoted[n - 1]),
    }
}

/// The plan of `rd` on `record` in `mode`; what cannot be planned is in
/// `refusals`.
pub fn plan(rd: &ResolvedDeployment, record: &TargetRecord, mode: Mode) -> Plan {
    let mut p = Plan::default();
    let pools: Vec<&pact_loader::serving::resolved::PoolNode> = rd.pools.iter().filter(|x| !x.outside).collect();

    // Each pool's backend.
    let mut framework: BTreeMap<String, String> = BTreeMap::new();
    for pool in &pools {
        match record.spelling("engines", &pool.engine.name, "backend-framework") {
            Some(f) => {
                framework.insert(pool.name.clone(), f.to_string());
            }
            None => p.refusals.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!(
                        "no backend-framework is spelled for engine '{}' (pool '{}') in {}",
                        pool.engine.name, pool.name, record.file
                    ),
                    "the Dynamo backend the engine is, as one word for the graph".to_string(),
                    format!(
                        "it spells a backend for {}",
                        names(&record.spellings.get("engines").map(|e| e.keys().cloned().collect::<Vec<_>>()).unwrap_or_default())
                    ),
                    format!(
                        "Add `engines: {{{}: {{backend-framework: …}}}}` under `spellings:` in {}, or render pool '{}' on another target.",
                        pool.engine.name, record.file, pool.name
                    ),
                )
                .on(if mode == Mode::Native { format!("pools.{}.engine", pool.name) } else { format!("pools.{}", pool.name) }),
            ),
        }
    }
    if mode != Mode::Native {
        p.unplaced = pools.iter().filter(|x| !framework.contains_key(&x.name)).map(|x| x.name.clone()).collect();
    }

    // The graphs.
    match mode {
        Mode::Native => {
            let mut by_framework: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for (pool, f) in &framework {
                by_framework.entry(f.as_str()).or_default().push(pool.clone());
            }
            if by_framework.len() > 1 {
                // The first pool of each backend, in pool order, with what it spells.
                let mut first: Vec<(String, &str)> = by_framework.iter().filter_map(|(f, ps)| ps.first().map(|p| (p.clone(), *f))).collect();
                first.sort();
                let pools_named: Vec<String> = first.iter().map(|(p, _)| p.clone()).collect();
                let spelled: Vec<String> = first.iter().map(|(_, f)| (*f).to_string()).collect();
                let count = match spelled.len() {
                    2 => "two".to_string(),
                    3 => "three".to_string(),
                    n => n.to_string(),
                };
                p.refusals.push(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!("backendFramework is graph-wide; pools {} spell {count} ({})", names(&pools_named), spelled.join(", ")),
                        "one backend for every pool of the graph".to_string(),
                        format!("their engines are {count} backends by {}", record.file),
                        "Render it staged (one graph per engine family), or run every pool on engines of one backend.".to_string(),
                    )
                    .on(format!("pools.{}.engine", pools_named.last().cloned().unwrap_or_default())),
                );
            }
            let framework_of_graph = if by_framework.len() == 1 { by_framework.keys().next().map(|k| (*k).to_string()) } else { None };
            let all: Vec<String> = pools.iter().map(|x| x.name.clone()).collect();
            for pool in &all {
                p.graph_of.insert(pool.clone(), 0);
            }
            p.graphs.push(Graph {
                name: object_name(record, &rd.deployment, None, None),
                framework: framework_of_graph,
                pools: all,
            });
        }
        Mode::Staged | Mode::Sidecar => {
            let mut by_framework: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for (pool, f) in &framework {
                by_framework.entry(f.as_str()).or_default().push(pool.clone());
            }
            let mut groups: Vec<(String, Vec<String>)> = by_framework.into_iter().map(|(f, ps)| (f.to_string(), ps)).collect();
            groups.sort_by(|a, b| a.1.first().cmp(&b.1.first()));
            let one = groups.len() == 1;
            for (i, (f, ps)) in groups.into_iter().enumerate() {
                for pool in &ps {
                    p.graph_of.insert(pool.clone(), i);
                }
                let name = if one {
                    object_name(record, &rd.deployment, None, None)
                } else {
                    object_name(record, &rd.deployment, ps.first().map(String::as_str), None)
                };
                p.graphs.push(Graph { name, framework: Some(f), pools: ps });
            }
        }
    }

    // Steps between pools, and edges between them.
    for step in &rd.route.steps {
        let from_pools = rd.work(&step.from).map(|w| w.pools.clone()).unwrap_or_default();
        let to_pools = rd.work(&step.to).map(|w| w.pools.clone()).unwrap_or_default();
        for a in &from_pools {
            for b in &to_pools {
                if a == b {
                    continue;
                }
                let coarse = PER_REQUEST.contains(&step.cadence.as_str());
                if p.together(a, b) {
                    if !coarse {
                        p.refusals.push(
                            Refusal::new(
                                CANNOT_CARRY,
                                format!(
                                    "route step {}->{} hands on per {} between pools '{a}' and '{b}', and Dynamo hands work between two components once per request",
                                    step.from, step.to, step.cadence
                                ),
                                "a step per request, or both works on one pool".to_string(),
                                String::new(),
                                "Run both works on one pool, or render on a target whose components hand on more often.".to_string(),
                            )
                            .on(format!("route.then.{}->{}", step.from, step.to)),
                        );
                    }
                } else if p.graph_of.contains_key(a) && p.graph_of.contains_key(b) {
                    if coarse {
                        p.crossing_steps.insert((step.from.clone(), step.to.clone()));
                    } else {
                        p.refusals.push(cross_refusal(&format!("route step {}->{}", step.from, step.to), &step.cadence, a, b).on(format!("route.then.{}->{}", step.from, step.to)));
                    }
                }
            }
        }
    }
    for e in rd.edges.iter().filter(|e| e.family == "cut" && e.from.kind == "pool" && e.to.kind == "pool" && e.from.name != e.to.name) {
        let cadence = e.cadence.clone().unwrap_or_else(|| "request".to_string());
        if PER_REQUEST.contains(&cadence.as_str()) {
            continue;
        }
        let (a, b) = (&e.from.name, &e.to.name);
        let what = format!("the {} hand-off from pool '{a}' to pool '{b}'", e.payload.clone().unwrap_or_default());
        if p.together(a, b) {
            p.refusals.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{what} passes per {cadence}, and Dynamo hands work between two components once per request"),
                    "a hand-off per request, or both ends on one pool".to_string(),
                    String::new(),
                    "Render on a target whose components hand on more often.".to_string(),
                )
                .on(format!("pools.{b}.runs")),
            );
        } else if p.graph_of.contains_key(a) && p.graph_of.contains_key(b) {
            p.refusals.push(cross_refusal(&what, &cadence, a, b).on(format!("pools.{b}.runs")));
        }
    }

    // Each pool's component type.
    for pool in &pools {
        let kinds: BTreeSet<String> = pool.runs.iter().filter_map(|w| rd.work(w).and_then(|x| x.kind.clone())).collect();
        if kinds.is_empty() {
            p.refusals.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("pool '{}' runs no work, and every Dynamo component has a type", pool.name),
                    "a pool that runs a kind of work".to_string(),
                    String::new(),
                    format!("Write `runs:` on pool '{}'.", pool.name),
                )
                .on(format!("pools.{}.runs", pool.name)),
            );
            continue;
        }
        let mut spelled = true;
        for k in &kinds {
            if record.spelling("work-kinds", k, "component-type").is_none() {
                spelled = false;
                p.refusals.push(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!("Dynamo has no component type for work kind '{k}' (pool '{}') in {}", pool.name, record.file),
                        format!("`work-kinds: {{{k}: {{component-type: …}}}}` under `spellings:`"),
                        format!(
                            "it spells a component type for {}",
                            names(&record.spellings.get("work-kinds").map(|e| e.keys().filter(|k| *k != AGGREGATE).cloned().collect::<Vec<_>>()).unwrap_or_default())
                        ),
                        format!("Render pool '{}' on another target.", pool.name),
                    )
                    .on(format!("pools.{}.runs", pool.name)),
                );
            }
        }
        if !spelled {
            continue;
        }
        let crosses = p
            .crossing_steps
            .iter()
            .any(|(a, b)| pool.runs.contains(a) || pool.runs.contains(b));
        let ty = if kinds.len() > 1 || crosses {
            record.spelling("work-kinds", AGGREGATE, "component-type")
        } else {
            kinds.iter().next().and_then(|k| record.spelling("work-kinds", k, "component-type"))
        };
        match ty {
            Some(t) => {
                p.types.insert(pool.name.clone(), t.to_string());
            }
            None => p.refusals.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("pool '{}' runs {} in one component, and {} spells no aggregate component type", pool.name, names(&kinds.iter().cloned().collect::<Vec<_>>()), record.file),
                    format!("`work-kinds: {{{AGGREGATE}: {{component-type: …}}}}` under `spellings:`"),
                    String::new(),
                    format!("Add the aggregate type to {}.", record.file),
                )
                .on(format!("pools.{}.runs", pool.name)),
            ),
        }
    }

    // A unit whose members differ is not a leader and its workers.
    for pool in &pools {
        if !pool.unit.members.is_empty() {
            let members: Vec<String> = pool.unit.members.iter().map(|m| m.name.clone()).collect();
            p.refusals.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!(
                        "the unit of pool '{}' has members {} that run different work, and a Dynamo multi-node component is one leader and one worker role of one engine",
                        pool.name,
                        names(&members)
                    ),
                    "one member running all the pool's work".to_string(),
                    "its roles are exactly `leader` and `worker`, each starting the same engine".to_string(),
                    format!("Render pool '{}' on a target whose units hold members of their own.", pool.name),
                )
                .on(format!("pools.{}.unit.members", pool.name)),
            );
        }
    }
    p
}

fn cross_refusal(what: &str, cadence: &str, a: &str, b: &str) -> Refusal {
    Refusal::new(
        CANNOT_CARRY,
        format!("{what} passes per {cadence} between pool '{a}' and pool '{b}', which are in two graphs"),
        "graphs that hand on at most once per request".to_string(),
        "only pact's walker passes anything between two graphs, once per request".to_string(),
        "Run both pools on engines of one backend, so they share a graph.".to_string(),
    )
}
