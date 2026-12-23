//! **The graphs written**, and their ops.
//!
//! Each graph is one object of the record's kind `graph`: annotations (the
//! mode, the revision, and the update strategy written as the target's own
//! default so none is left to it), the backend, then its components — the
//! frontend first, then one per pool and device class, sorted. A pool whose
//! unit spans several machines is a multi-node component whose `leader` and
//! `worker` roles each carry their own pod template; every other pool has one
//! pod template. Pod templates are `crate::kube`'s, their container renamed
//! as the record says Dynamo needs it. The frontend carries the router's mode
//! (from the choosers' spellings), admission, and what a failed hand-off
//! between two components of the graph does.
//!
//! **The runtime.** Every engine pod that answers calls runs Dynamo's runtime
//! beside the engine, as an init container: the one the record names for that
//! engine under `beside:` (or `any`'s), started with the arguments and
//! variables it gives, their references filled from the engine it is beside.
//! The engine then registers with Dynamo's discovery whatever its own launch
//! is: Dynamo's sidecar mode. A worker of
//! a member that serves from its leader answers nothing and carries none.
//! Every component of a type Dynamo holds to a runtime version is written
//! the record's version (`runtimeVersionOverride`), canonical
//! `MAJOR.MINOR.PATCH`. A record that names no runtime, or a version that is
//! not canonical, is refused: workers that never register leave the
//! frontend's router nothing to route to.
//!
//! Ops: one `build` per graph, disturbing the unit of every pool in it, and
//! one `verify` waiting on the graph's state.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::ids::unit as unit_id;
use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};
use serde_json::json;

use super::GRAPH;
use super::claims::{Claims, text};
use super::plan::{Graph, Plan, plan};
use crate::contract::{Lock, Mode, Phase, Piece, Refusal, Slice};
use crate::kube::{PodTemplate, Role, config_map, environment, pod_template, quantity, seal, writes};
use crate::launch::{Assembled, assemble, beside};
use crate::names::{DEPLOYMENT, REVISION, dns, every_pod_serves, pod_labels_of};
use crate::record::{CANNOT_CARRY, Companion, TargetRecord};
use crate::write::{Draft, Writer};

/// The annotation saying which mode a graph was rendered in.
pub const MODE_ANNOTATION: &str = "pact/mode";

fn refuse_unspelled(w: &mut Writer, what: &str, wanted: &str) {
    let file = w.record().file.clone();
    w.refuse(
        Refusal::new(
            CANNOT_CARRY,
            format!("{file} spells no {what}"),
            wanted.to_string(),
            String::new(),
            format!("Add it under `spellings:` in {file}."),
        )
        .at(file),
    );
}

/// One component of a graph: a pool on one device class.
struct Component {
    name: String,
    class: Option<String>,
    replicas: i64,
}

fn components_of(pool: &PoolNode) -> Vec<Component> {
    let base = pool.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1);
    if pool.assignment.len() > 1 {
        return pool
            .assignment
            .iter()
            .map(|g| Component {
                name: dns(&format!("{}-{}", pool.name, g.class), &g.id, 63),
                class: Some(g.class.clone()),
                replicas: g.members_at_least.unwrap_or(1),
            })
            .collect();
    }
    vec![Component {
        name: dns(&pool.name, &pool.id, 63),
        class: None,
        replicas: pool.assignment.first().and_then(|g| g.members_at_least).unwrap_or(base),
    }]
}

/// The pool as the pod template of `role` starts it: a unit that serves from
/// its leader has no probes on its workers, which do not answer on the port
/// the probes ask.
fn launched(pool: &PoolNode, role: Role) -> PoolNode {
    let mut p = pool.clone();
    if role == Role::Worker && pool.engine.launch.as_ref().is_some_and(|l| l.serves_from == "leader") {
        p.engine.probes.clear();
    }
    p
}

/// The pack domain of pool `p`'s components, when it keeps its machines
/// packed inside one level the record spells.
fn pack_domain(rd: &ResolvedDeployment, record: &TargetRecord, pool: &PoolNode) -> Result<Option<String>, String> {
    let level = pool
        .assignment
        .first()
        .and_then(|g| g.keep_together.clone())
        .or_else(|| rd.field(&format!("pools.{}.runs-on.keep-together.level", pool.name)).map(text));
    let Some(level) = level else {
        return Ok(None);
    };
    let mode = pool
        .assignment
        .first()
        .and_then(|g| g.keep_together_mode.clone())
        .or_else(|| rd.field(&format!("pools.{}.runs-on.keep-together.mode", pool.name)).map(text))
        .unwrap_or_else(|| "pack".to_string());
    if mode != "pack" {
        return Err(format!("a Dynamo component packs its pods inside one domain and has no way to {mode} them"));
    }
    if record.spelling("clusters", &rd.cluster.name, "cluster-topology").is_none() {
        return Err(format!("{} names no ClusterTopology for cluster '{}'", record.file, rd.cluster.name));
    }
    match record.spelling("levels", &level, "pack-domain") {
        Some(d) => Ok(Some(d.to_string())),
        None => Err(format!("{} spells no pack domain for level '{level}'", record.file)),
    }
}

/// The Dynamo runtime the record runs beside `engine`: its entry under
/// `beside:`, or `any`'s. Refused when it names none, or one whose version is
/// not canonical.
fn runtime<'r>(record: &'r TargetRecord, engine: &str, w: &mut Writer) -> Option<&'r Companion> {
    let file = record.file.clone();
    let Some(c) = record.beside.get(engine).or_else(|| record.beside.get("any")) else {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("{file} names no Dynamo runtime to run beside engine '{engine}', so no worker would register with Dynamo's discovery and the frontend's router would reach none"),
                format!("`beside.{engine}` (or `beside.any`) with `name`, `image`, `restart-policy` and `version`"),
                format!("{file} names {}", if record.beside.is_empty() { "none".to_string() } else { record.beside.keys().cloned().collect::<Vec<_>>().join(", ") }),
                format!("Name the runtime image and its Dynamo version under `beside.{engine}` in {file}."),
            )
            .at(file),
        );
        return None;
    };
    let parts: Vec<&str> = c.version.split('.').collect();
    let canonical = parts.len() == 3
        && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0')));
    if !canonical {
        let version = &c.version;
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("the Dynamo runtime version '{version}' in {file} is not MAJOR.MINOR.PATCH, and Dynamo admits no other override"),
                "a version such as `1.7.0`: three whole numbers, no leading zeros, no prefix or suffix".to_string(),
                format!("{file} says '{version}'"),
                format!("Write the runtime's version as MAJOR.MINOR.PATCH under `beside:` in {file}."),
            )
            .at(file),
        );
        return None;
    }
    Some(c)
}

/// Put the runtime beside the engine in `pod`.
fn with_runtime(s: &Slice, w: &mut Writer, pod: &mut Draft, pool: &PoolNode, c: &Companion, as_its_kind: bool) {
    let a = beside(s.resolved, pool, s.record, s.substrate, c, as_its_kind);
    for r in &a.refusals {
        w.refuse(r.clone());
    }
    w.push(pod, "pod-init-containers", &[], json!({}));
    w.set(pod, "init-container-name", &["0"], json!(c.name));
    w.set(pod, "init-container-image", &["0"], json!(c.image));
    w.set(pod, "init-container-restart-policy", &["0"], json!(c.restart_policy));
    if !c.command.is_empty() {
        w.set(pod, "init-container-command", &["0"], json!(c.command));
    }
    if !a.leader.is_empty() {
        w.set(pod, "init-container-args", &["0"], json!(a.leader));
    }
    environment(w, pod, "init-container-env", "init-env", "0", &a);
    resources(w, pod, "init-container-request", c.cores.as_deref(), c.memory.as_deref());
    resources(w, pod, "init-container-limit", c.cores_at_most.as_deref(), c.memory_at_most.as_deref());
    if c.mounts && let Some(mounts) = w.path_of("container-mounts", &["0"]).and_then(|p| pod.at(&p)) {
        w.set(pod, "init-container-mounts", &["0"], mounts);
    }
}

/// The processor and memory a container of the target's own asks for, or may
/// use, as `slot` says.
fn resources(w: &mut Writer, pod: &mut Draft, slot: &str, cores: Option<&str>, memory: Option<&str>) {
    for (what, value) in [("cores", cores.map(str::to_string)), ("memory", memory.and_then(quantity))] {
        if let (Some(value), Some(name)) = (value, w.spelling("takes", what, "resource")) {
            w.set(pod, slot, &["0", &name], json!(value));
        }
    }
}

/// Render `s` in `mode`.
pub fn render(s: &Slice, lock: &Lock, mode: Mode, w: &mut Writer) {
    let rd = s.resolved;
    let record = s.record;
    let plan = plan(rd, record, mode);
    for r in &plan.refusals {
        w.refuse(r.clone());
    }
    let mut claims = Claims::new(s);
    for p in &plan.unplaced {
        claims.refused(&format!("pools.{p}"));
    }
    // Counted outside `pact`, the graph's own scaling adapter owns the counts.
    for c in super::CO_WRITERS {
        if !(s.counted_outside() && c == super::ADAPTER) {
            w.disabled(c);
        }
    }
    let components: usize = 1 + plan
        .graphs
        .iter()
        .map(|g| g.pools.iter().filter_map(|p| rd.pool(p)).map(|p| components_of(p).len()).sum::<usize>())
        .max()
        .unwrap_or(0);
    if let Some(limit) = record.limit("components").and_then(|l| l.value.as_deref()).and_then(|v| v.parse::<usize>().ok())
        && components > limit
    {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("a graph of deployment '{}' would hold {components} components, its frontend among them", rd.deployment),
                format!("at most {limit}, as {} says", record.file),
                String::new(),
                "Split the deployment, or render it on another target.".to_string(),
            )
            .at(record.file.clone()),
        );
    }

    let frontend = frontend_env(s, &plan, &mut claims, w);
    for g in &plan.graphs {
        write_graph(s, lock, mode, g, &plan, &frontend, &mut claims, w);
    }
    claim_route(s, &plan, &mut claims, w);
    claim_hand_offs(s, &plan, &mut claims, w);
    for k in &rd.keeps {
        claims.hold(w, &format!("keeps.{}.stale-at-most", k.name), "keeps.*.stale-at-most");
    }
    claims.read(w, "work");
    if s.counted_outside() {
        w.left_counts_out();
    }
    w.wrote(writes(s));
    claims.finish(w, "a Dynamo graph has no place for it");
}

/// What the deployment says of the frontend: its variables, and the file its
/// router's own cost model is set in, when a chooser's weight sets it.
struct Frontend {
    env: BTreeMap<String, String>,
    /// `(whole path, text)`.
    policy: Option<(String, String)>,
}

/// The weights of the choosers as the router's own cost model takes them. A
/// scorer the record gives a `parameter` counts `against` another: its weight
/// over that one's is the parameter's value, since only the proportion
/// between two terms of a sum chooses. A lone chooser's weight changes
/// nothing, and is read as it is.
fn weights(s: &Slice, claims: &mut Claims, w: &mut Writer) -> Option<(String, String)> {
    let record = s.record;
    let scored: Vec<(&str, f64)> = s.resolved.route.choosers.iter().filter(|c| record.spelling("scorers", &c.scorer, "router-mode").is_some()).map(|c| (c.scorer.as_str(), c.weight.unwrap_or(1.0))).collect();
    let mut parameters: BTreeMap<String, f64> = BTreeMap::new();
    let mut written: BTreeSet<&str> = BTreeSet::new();
    if let [(only, _)] = scored.as_slice() {
        written.insert(only);
    }
    for (scorer, weight) in &scored {
        let (Some(parameter), Some(against)) = (record.spelling("scorers", scorer, "parameter"), record.spelling("scorers", scorer, "against")) else {
            continue;
        };
        if let Some((base, over)) = scored.iter().find(|(n, over)| *n == against && *over > 0.0) {
            parameters.insert(parameter.to_string(), weight / over);
            written.extend([*scorer, *base]);
        }
    }
    let sp = |k: &str| record.spelling("frontend", "policy", k).map(str::to_string);
    let policy = match (parameters.is_empty(), sp("type"), sp("path")) {
        (true, _, _) => None,
        (false, Some(kind), Some(path)) => {
            let roles: BTreeSet<&String> = record.spellings.get("work-kinds").into_iter().flat_map(|k| k.values()).filter_map(|k| k.get("selects-as")).collect();
            let each = json!({"type": kind, "parameters": parameters});
            let selection: serde_json::Map<String, serde_json::Value> = roles.into_iter().map(|r| (r.clone(), each.clone())).collect();
            Some((path, crate::yaml::emit(&json!({"worker_selection": selection}))))
        }
        (false, _, _) => {
            refuse_unspelled(w, "file for the router's cost model", "`frontend: {policy: {type: …, path: …, env: …}}`");
            None
        }
    };
    for (scorer, _) in &scored {
        let field = format!("route.chooses-by.{scorer}.weight");
        if written.contains(scorer) {
            claims.read(w, &field);
        } else {
            claims.unrendered(w, &field, &format!("{} gives no parameter of Dynamo's cost model it is weighed by", record.file));
        }
    }
    policy
}

/// The frontend's environment: the router's mode and its cost model,
/// admission, whether a session stays with its member, and what a failed
/// hand-off between two components does.
fn frontend_env(s: &Slice, plan: &Plan, claims: &mut Claims, w: &mut Writer) -> Frontend {
    let rd = s.resolved;
    let record = s.record;
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut modes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let policy = weights(s, claims, w);
    if let Some((path, _)) = &policy {
        match record.spelling("frontend", "policy", "env") {
            Some(name) => {
                env.insert(name.to_string(), path.clone());
            }
            None => refuse_unspelled(w, "variable naming the router's file", "`frontend: {policy: {env: …}}`"),
        }
    }
    if let Some(by) = &rd.route.sticks_by
        && let (Some(name), Some(value)) = (record.spelling("sticks-by", by, "env"), record.spelling("sticks-by", by, "value"))
        && claims.at("route.sticks-by").is_some()
    {
        env.insert(name.to_string(), value.to_string());
        if let Some(m) = record.spelling("sticks-by", by, "router-mode") {
            modes.entry(m.to_string()).or_default().push(format!("keeping each {by} with its member"));
        }
        claims.read(w, "route.sticks-by");
    }
    for c in &rd.route.choosers {
        if let Some(m) = record.spelling("scorers", &c.scorer, "router-mode") {
            modes.entry(m.to_string()).or_default().push(format!("chooser '{}'", c.scorer));
            for f in claims.open(&format!("route.chooses-by.{}", c.scorer)) {
                claims.read(w, &f.path);
            }
        }
    }
    if let Some(f) = claims.at("route.admits.memory-under") {
        match (record.spelling("admits", "memory-under", "env"), record.spelling("admits", "memory-under", "router-mode")) {
            (Some(name), mode) => {
                env.insert(name.to_string(), text(f));
                if let Some(m) = mode {
                    modes.entry(m.to_string()).or_default().push("admission".to_string());
                }
                claims.read(w, "route.admits.memory-under");
            }
            (None, _) => claims.settle(w, f, &format!("{} spells no admission by memory", record.file)),
        }
    }
    if modes.len() > 1 {
        let said: Vec<String> = modes.iter().map(|(m, who)| format!("{m} (for {})", who.join(", "))).collect();
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("a Dynamo frontend runs one router mode, and this deployment's choosers and admission spell {}", said.join(" and ")),
                "choosers and admission that spell one router mode".to_string(),
                String::new(),
                "Choose by scorers of one mode, or render on another target.".to_string(),
            )
            .on("route.chooses-by"),
        );
    }
    if let Some(m) = modes.keys().next() {
        match record.spelling("frontend", "env", "router-mode") {
            Some(name) => {
                env.insert(name.to_string(), m.clone());
            }
            None => refuse_unspelled(w, "variable for the frontend's router mode", "`frontend: {env: {router-mode: …}}`"),
        }
    }
    // What a failed hand-off between two components of one graph does.
    let mut failure: BTreeMap<String, (String, String)> = BTreeMap::new();
    for h in &rd.hand_offs {
        let (Some(a), Some(b)) = (h.from.as_deref(), h.to.as_deref()) else { continue };
        if rd.pool(a).is_none() || rd.pool(b).is_none() || !plan.together(a, b) {
            continue;
        }
        let path = format!("hand-offs.{}.on-failure", h.name);
        let Some(f) = claims.at(&path) else { continue };
        let value = text(f);
        match (record.spelling("hand-off-failure", &value, "env"), record.spelling("hand-off-failure", &value, "value")) {
            (Some(name), Some(v)) => {
                if let Some((was, by)) = failure.get(name)
                    && was != v
                {
                    w.refuse(
                        Refusal::new(
                            CANNOT_CARRY,
                            format!("hand-offs '{by}' and '{}' fail two ways, and a Dynamo frontend fails every hand-off of its graph one way", h.name),
                            "one `on-failure:` for every hand-off between pools of one graph".to_string(),
                            String::new(),
                            "Give the hand-offs one `on-failure:`, or render it staged.".to_string(),
                        )
                        .on(path.clone()),
                    );
                }
                failure.insert(name.to_string(), (v.to_string(), h.name.clone()));
                env.insert(name.to_string(), v.to_string());
                claims.read(w, &path);
            }
            _ => claims.settle(w, f, &format!("{} spells no way for a hand-off to {value}", record.file)),
        }
    }
    fixed_env(record, &mut env, w);
    Frontend { env, policy }
}

/// What `spellings.frontend` may hold, each with the keys read from it;
/// `None` for the site's own variables, whose names are the target's.
const FRONTEND: [(&str, Option<&[&str]>); 4] = [
    ("component", Some(&["name", "component-type", "replicas", "image", "cores", "memory", "cores-at-most", "memory-at-most"])),
    ("policy", Some(&["env", "path", "type"])),
    ("env", Some(&["router-mode"])),
    ("starts-with", None),
];

/// The variables the site starts every frontend with
/// (`spellings.frontend.starts-with`), beside the ones the deployment decides.
/// Refused: one the deployment's own lines already set, and any key under
/// `spellings.frontend` nothing reads, which would be dropped in silence.
fn fixed_env(record: &TargetRecord, env: &mut BTreeMap<String, String>, w: &mut Writer) {
    let refuse = |w: &mut Writer, fact: String, wanted: String, action: String| {
        w.refuse(Refusal::new(CANNOT_CARRY, fact, wanted, String::new(), action).at(record.file.clone()));
    };
    let spelled = record.spellings.get("frontend").into_iter().flatten();
    for (what, keys) in spelled {
        let known = FRONTEND.iter().find(|(k, _)| k == what);
        let unread: Vec<String> = match known {
            None => vec![what.clone()],
            Some((_, None)) => Vec::new(),
            Some((_, Some(read))) => keys.keys().filter(|k| !read.contains(&k.as_str())).map(|k| format!("{what}.{k}")).collect(),
        };
        for key in unread {
            refuse(
                w,
                format!("{} writes `spellings.frontend.{key}`, which nothing reads, so no frontend would have it", record.file),
                "`component`, `policy`, `env: {router-mode: …}` or `starts-with: {<variable>: <value>}`".to_string(),
                format!("Write a variable every frontend starts with under `spellings.frontend.starts-with` in {}, or take the line out.", record.file),
            );
        }
        if what == "starts-with" {
            for (name, value) in keys {
                if let Some(was) = env.get(name) {
                    refuse(
                        w,
                        format!("{} starts every frontend with '{name}', which this deployment already sets to '{was}'", record.file),
                        "one writer of each variable".to_string(),
                        format!("Take '{name}' out of `spellings.frontend.starts-with` in {}.", record.file),
                    );
                    continue;
                }
                env.insert(name.clone(), value.clone());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_graph(
    s: &Slice,
    lock: &Lock,
    mode: Mode,
    g: &Graph,
    plan: &Plan,
    frontend: &Frontend,
    claims: &mut Claims,
    w: &mut Writer,
) {
    let rd = s.resolved;
    let record = s.record;
    let mut d = w.draft(GRAPH, &g.name);
    w.set(&mut d, "graph-annotation", &[MODE_ANNOTATION], json!(mode.word()));
    w.set(&mut d, "graph-annotation", &[REVISION], json!(lock.short()));
    match (record.spelling("annotations", "update-strategy", "key"), record.spelling("annotations", "update-strategy", "value")) {
        (Some(k), Some(v)) => {
            w.set(&mut d, "graph-annotation", &[k], json!(v));
        }
        _ => refuse_unspelled(w, "update strategy", "`annotations: {update-strategy: {key: …, value: …}}`"),
    }
    if let Some(f) = &g.framework {
        w.set(&mut d, "backend-framework", &[], json!(f));
    }

    // The frontend.
    let mut index = 0usize;
    let front_name = record.spelling("frontend", "component", "name").unwrap_or("frontend").to_string();
    w.push(&mut d, "components", &[], json!({}));
    let i = index.to_string();
    w.set(&mut d, "component-name", &[&i], json!(front_name));
    match record.spelling("frontend", "component", "component-type") {
        Some(t) => {
            w.set(&mut d, "component-type", &[&i], json!(t));
        }
        None => refuse_unspelled(w, "frontend component type", "`frontend: {component: {component-type: …}}`"),
    }
    let replicas = rd
        .route
        .copies
        .or_else(|| record.spelling("frontend", "component", "replicas").and_then(|r| r.parse::<i64>().ok()))
        .unwrap_or(1);
    w.set(&mut d, "component-replicas", &[&i], json!(replicas));
    claims.read(w, "route.copies");
    // The frontend is of the version of the runtimes it routes to.
    let runtimes: BTreeMap<&str, Option<&Companion>> = {
        let engines: BTreeSet<&str> = g.pools.iter().filter_map(|p| rd.pool(p)).map(|p| p.engine.name.as_str()).collect();
        engines.into_iter().map(|e| (e, runtime(record, e, w))).collect()
    };
    let versions: BTreeSet<&str> = runtimes.values().flatten().map(|c| c.version.as_str()).collect();
    if versions.len() > 1 {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("graph '{}' would run Dynamo runtimes of versions {} behind one frontend", g.name, versions.iter().copied().collect::<Vec<_>>().join(" and ")),
                "one `version:` for the runtimes beside the engines of one graph".to_string(),
                String::new(),
                format!("Give the engines' entries under `beside:` in {} one `version:`.", record.file),
            )
            .at(record.file.clone()),
        );
    }
    if let Some(version) = versions.iter().next() {
        w.set(&mut d, "component-runtime-version", &[&i], json!(version));
    }
    let pod = frontend_pod(s, lock, frontend, w);
    w.put(&mut d, "component-pod-template", &[&i], pod);
    index += 1;

    // The pools.
    let container = record.spelling("containers", "engine", "name").map(str::to_string);
    if container.is_none() {
        refuse_unspelled(w, "container name for an engine", "`containers: {engine: {name: …}}`");
    }
    let mut units: BTreeSet<String> = BTreeSet::new();
    let mut topology = false;
    for pool in g.pools.iter().filter_map(|p| rd.pool(p)) {
        units.insert(unit_id(&rd.deployment, &pool.name));
        let as_leader = launched(pool, Role::Leader);
        let as_worker = launched(pool, Role::Worker);
        let a = assemble(rd, &as_leader, record, s.substrate);
        for r in &a.refusals {
            w.refuse(r.clone());
        }
        let runtime = runtimes.get(pool.engine.name.as_str()).copied().flatten();
        let labels = pod_labels_of(rd, &pool.name, &s.wanted_pod_labels, true);
        let worker_labels = pod_labels_of(rd, &pool.name, &s.wanted_pod_labels, every_pod_serves(pool));
        let pack = pack_domain(rd, record, pool);
        for c in components_of(pool) {
            if c.name.eq_ignore_ascii_case(&front_name) {
                w.refuse(
                    Refusal::new(
                        CANNOT_CARRY,
                        format!("pool '{}' would be the component '{}', which is the frontend's name", pool.name, c.name),
                        "component names unique in the graph".to_string(),
                        String::new(),
                        format!("Rename pool '{}'.", pool.name),
                    )
                    .on(format!("pools.{}", pool.name)),
                );
            }
            let i = index.to_string();
            w.push(&mut d, "components", &[], json!({}));
            w.set(&mut d, "component-name", &[&i], json!(c.name));
            if let Some(t) = plan.types.get(&pool.name) {
                w.set(&mut d, "component-type", &[&i], json!(t));
            }
            if s.counted_outside() {
                w.set(&mut d, "component-scaling-adapter", &[&i], json!({}));
            } else {
                w.set(&mut d, "component-replicas", &[&i], json!(c.replicas));
            }
            if let Some(size) = pool.takes.shared_memory.as_deref().and_then(quantity) {
                w.set(&mut d, "component-shared-memory", &[&i], json!(size));
            }
            if let Some(c) = runtime {
                w.set(&mut d, "component-runtime-version", &[&i], json!(c.version));
            }
            let template = |role: Role, w: &mut Writer| {
                let mut pod = pod_template(
                    w,
                    &PodTemplate {
                        rd,
                        pool: if role == Role::Worker { &as_worker } else { &as_leader },
                        launch: &a,
                        role,
                        class: c.class.as_deref(),
                        labels: if role == Role::Worker { &worker_labels } else { &labels },
                    },
                );
                if let Some(name) = &container {
                    w.set(&mut pod, "container-name", &["0"], json!(name));
                }
                // The runtime beside every engine that answers calls.
                if let Some(rt) = runtime
                    && (role == Role::Leader || every_pod_serves(pool))
                {
                    // A pool that answers whole requests inside its graph is
                    // registered as that, whatever kind of work it runs.
                    let whole = s.record.spelling("work-kinds", super::plan::AGGREGATE, "component-type");
                    let as_its_kind = plan.types.get(&pool.name).map(|t| t.as_str()) != whole;
                    with_runtime(s, w, &mut pod, pool, rt, as_its_kind);
                }
                updates(w, &mut pod, pool);
                seal(w, &mut pod, rd, lock, Some(pool));
                pod
            };
            if pool.unit.pods > 1 {
                w.set(&mut d, "component-node-count", &[&i], json!(pool.unit.pods));
                for (r, (role, word, count)) in [(Role::Leader, "leader", 1), (Role::Worker, "worker", pool.unit.pods as i64 - 1)].into_iter().enumerate() {
                    let r = r.to_string();
                    let Some(name) = record.spelling("roles", word, "name").map(str::to_string) else {
                        refuse_unspelled(w, &format!("name for a multi-node component's {word} role"), &format!("`roles: {{{word}: {{name: …}}}}`"));
                        continue;
                    };
                    w.push(&mut d, "component-roles", &[&i], json!({}));
                    w.set(&mut d, "role-name", &[&i, &r], json!(name));
                    w.set(&mut d, "role-replicas", &[&i, &r], json!(count));
                    let pod = template(role, w);
                    w.put(&mut d, "role-pod-template", &[&i, &r], pod);
                }
            } else {
                let pod = template(Role::Leader, w);
                w.put(&mut d, "component-pod-template", &[&i], pod);
            }
            if let Ok(Some(domain)) = &pack {
                w.set(&mut d, "component-pack-domain", &[&i], json!(domain));
                topology = true;
            }
            index += 1;
        }
        claim_pool(pool, &a, &pack, claims, w);
    }
    if topology && let Some(t) = record.spelling("clusters", &rd.cluster.name, "cluster-topology") {
        w.set(&mut d, "topology-name", &[], json!(t));
    }
    let file = format!("{}.yaml", g.name);
    let id = w.finish(d, GRAPH, &g.name, &file);
    w.op(&id, Phase::Build, units.into_iter().collect());
    match record.spelling("status", "ready", "value") {
        Some(v) => {
            let v = v.to_string();
            w.verify(&id, "graph-state", &[], &v);
        }
        None => refuse_unspelled(w, "state a ready graph holds", "`status: {ready: {value: …}}`"),
    }
}

/// How many members of `pool` may be extra, and how many missing, while they
/// are replaced: annotations of the pool's own pods, since on the graph they
/// would take the frontend down with it. They are read for a component of one
/// machine alone.
fn updates(w: &mut Writer, pod: &mut Draft, pool: &PoolNode) {
    let Some(u) = pool.updates.as_ref().filter(|_| pool.unit.pods <= 1) else { return };
    for (leaf, n) in [("extra-at-most", u.extra_at_most), ("missing-at-most", u.missing_at_most)] {
        match w.spelling("updates", leaf, "annotation") {
            Some(key) => {
                w.set(pod, "pod-annotation", &[&key], json!(n.to_string()));
            }
            None => refuse_unspelled(w, "count of members in an update", &format!("`updates: {{{leaf}: {{annotation: …}}}}`")),
        }
    }
}

/// The frontend's pod template: the deployment's label, one
/// container of the record's image and name, and the frontend's environment.
fn frontend_pod(s: &Slice, lock: &Lock, frontend: &Frontend, w: &mut Writer) -> Draft {
    let rd = s.resolved;
    let record = s.record;
    let mut pod = Draft::new();
    w.set(&mut pod, "pod-label", &[DEPLOYMENT], json!(dns(&rd.deployment, &rd.deployment, 63)));
    w.push(&mut pod, "pod-containers", &[], json!({}));
    match record.spelling("containers", "engine", "name") {
        Some(n) => {
            w.set(&mut pod, "container-name", &["0"], json!(n));
        }
        None => refuse_unspelled(w, "container name", "`containers: {engine: {name: …}}`"),
    }
    match record.spelling("frontend", "component", "image") {
        Some(image) => {
            w.set(&mut pod, "container-image", &["0"], json!(image));
        }
        None => refuse_unspelled(w, "frontend image", "`frontend: {component: {image: …}}`"),
    }
    environment(w, &mut pod, "container-env", "env", "0", &Assembled { env: frontend.env.clone(), ..Assembled::default() });
    let said = |key: &str| record.spelling("frontend", "component", key);
    resources(w, &mut pod, "container-request", said("cores"), said("memory"));
    resources(w, &mut pod, "container-limit", said("cores-at-most"), said("memory-at-most"));
    if let Some((path, text)) = &frontend.policy {
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
        let labels = [(DEPLOYMENT.to_string(), dns(&rd.deployment, &rd.deployment, 63))];
        let map = config_map(w, rd, None, "router", &labels, &BTreeMap::from([(file.to_string(), text.clone())]));
        w.push(&mut pod, "pod-volumes", &[], json!({}));
        w.set(&mut pod, "volume-name", &["0"], json!("pact-router"));
        w.set(&mut pod, "volume-config-map", &["0"], json!(map));
        w.push(&mut pod, "container-mounts", &["0"], json!({}));
        w.set(&mut pod, "mount-name", &["0", "0"], json!("pact-router"));
        w.set(&mut pod, "mount-path", &["0", "0"], json!(folder));
    }
    seal(w, &mut pod, rd, lock, None);
    pod
}

/// What becomes of pool `pool`'s fields.
fn claim_pool(pool: &PoolNode, a: &Assembled, pack: &Result<Option<String>, String>, claims: &mut Claims, w: &mut Writer) {
    let p = &pool.name;
    let unspelled = &a.unspelled;
    // What only a launch writes, and this one does not.
    for (rest, why) in &a.unwritten {
        if let Some(f) = claims.at(&format!("pools.{p}.{rest}")) {
            claims.settle(w, f, why);
        }
    }
    if let Some(why) = a.work_unwritten("kind") {
        for wk in &pool.runs {
            if let Some(f) = claims.at(&format!("work.{wk}.kind")) {
                claims.settle(w, f, why);
            }
        }
    }
    for part in ["engine", "models", "runs", "can-run", "runs-on.devices"] {
        claims.read(w, &format!("pools.{p}.{part}"));
    }
    if !pool.unit.members.is_empty() {
        // The plan refused them, naming the path.
        claims.refused(&format!("pools.{p}.unit.members"));
    }
    claims.read(w, &format!("pools.{p}.unit"));
    claims.read(w, &format!("replicas.pools.{p}.at-least"));
    if let Some(f) = claims.at(&format!("pools.{p}.precision"))
        && text(f) == "checkpoint"
    {
        claims.read(w, &format!("pools.{p}.precision"));
    }
    claims.unrendered(
        w,
        &format!("pools.{p}.precision"),
        "a Dynamo graph has no place for a pool's number formats; only the engine's own settings would carry them",
    );
    if pool.engine.settings.is_empty() {
        claims.read(w, &format!("pools.{p}.settings"));
    }
    for setting in &pool.engine.settings {
        let path = format!("pools.{p}.settings.{}", setting.neutral);
        if unspelled.contains(&setting.neutral) {
            claims.carried(w, &path, Piece::EngineAgent, "the engine's record spells no flag for it, so the engine agent writes it once the engine runs");
        } else {
            claims.read(w, &path);
        }
    }
    if pool.unit.pods > 1 {
        claims.unrendered(w, &format!("pools.{p}.updates"), "a component of several machines is replaced whole, by the operator's own counts");
    } else {
        claims.read(w, &format!("pools.{p}.updates"));
    }
    match pack {
        Ok(Some(_)) => claims.read(w, &format!("pools.{p}.runs-on.keep-together")),
        Ok(None) => {}
        Err(why) => claims.unrendered(w, &format!("pools.{p}.runs-on.keep-together"), why),
    }
}

/// What becomes of the route's fields.
fn claim_route(s: &Slice, plan: &Plan, claims: &mut Claims, w: &mut Writer) {
    let rd = s.resolved;
    let record = s.record;
    if plan.graphs.len() > 1 {
        for f in ["route.starts-at", "route.answers-from"] {
            claims.carried(w, f, Piece::Walker, "a request starts in one graph and is answered from another; the walker takes it between them");
        }
    } else {
        claims.read(w, "route.starts-at");
        claims.read(w, "route.answers-from");
    }
    if let Some(api) = rd.route.api.as_deref() {
        if record.spellings.get("apis").is_some_and(|a| a.contains_key(api)) {
            claims.read(w, "route.api");
        } else {
            claims.unrendered(w, "route.api", &format!("{} says nothing of a Dynamo frontend serving '{api}'", record.file));
        }
    }
    claims.hold(w, "route.when-the-picker-is-down", "route.when-the-picker-is-down");
    for step in &rd.route.steps {
        let pattern = format!("route.then.{}->{}", step.from, step.to);
        if plan.crossing_steps.contains(&(step.from.clone(), step.to.clone())) {
            claims.carried(w, &pattern, Piece::Walker, "the step leaves one Dynamo graph for another; the walker takes the request between their frontends");
        } else {
            claims.read(w, &pattern);
        }
    }
}

/// What becomes of the hand-offs' fields: one between two components of a
/// graph is Dynamo's own; one between graphs is the walker's.
fn claim_hand_offs(s: &Slice, plan: &Plan, claims: &mut Claims, w: &mut Writer) {
    let rd = s.resolved;
    for h in &rd.hand_offs {
        let (Some(a), Some(b)) = (h.from.as_deref(), h.to.as_deref()) else { continue };
        if rd.pool(a).is_none() || rd.pool(b).is_none() {
            continue;
        }
        let base = format!("hand-offs.{}", h.name);
        if plan.together(a, b) {
            for part in ["from", "to", "carries", "every", "how"] {
                claims.read(w, &format!("{base}.{part}"));
            }
            claims.hold(w, &format!("{base}.stale-at-most"), "hand-offs.*.stale-at-most");
            claims.unrendered(w, &base, "the engines' connectors move it; a Dynamo graph names no transport");
        } else if plan.graph_of.contains_key(a) && plan.graph_of.contains_key(b) {
            claims.carried(w, &base, Piece::Walker, "the hand-off is between two Dynamo graphs; the walker passes it, once per request");
        }
    }
}
