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
//! beside the engine, as an init container named as the record says
//! (`spellings.runtime.sidecar`), so the engine registers with Dynamo's
//! discovery whatever its own launch is: Dynamo's sidecar mode. A worker of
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
use crate::kube::{PodTemplate, Role, pod_template};
use crate::launch::{Assembled, assemble};
use crate::names::{DEPLOYMENT, REVISION, dns, every_pod_serves, pod_labels_of};
use crate::record::{CANNOT_CARRY, TargetRecord};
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

/// The Dynamo runtime every engine pod runs beside the engine:
/// `(container name, image, restart policy, version)`, as the record spells
/// it; refused when it spells none, or a version that is not canonical.
fn runtime(w: &mut Writer) -> Option<(String, String, String, String)> {
    let file = w.record().file.clone();
    let sp = |w: &Writer, k: &str| w.record().spelling("runtime", "sidecar", k).map(str::to_string);
    let (Some(name), Some(image), Some(policy), Some(version)) = (sp(w, "name"), sp(w, "image"), sp(w, "restart-policy"), sp(w, "version")) else {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("{file} names no Dynamo runtime to run beside the engines, so no worker would register with Dynamo's discovery and the frontend's router would reach none"),
                "`spellings.runtime.sidecar` with `name`, `image`, `restart-policy` and `version`".to_string(),
                format!("{file} spells none"),
                format!("Name the runtime image and its Dynamo version under `spellings.runtime.sidecar` in {file}."),
            )
            .at(file),
        );
        return None;
    };
    let canonical = {
        let parts: Vec<&str> = version.split('.').collect();
        parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0')))
    };
    if !canonical {
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("the Dynamo runtime version '{version}' in {file} is not MAJOR.MINOR.PATCH, and Dynamo admits no other override"),
                "a version such as `1.7.0`: three whole numbers, no leading zeros, no prefix or suffix".to_string(),
                format!("{file} spells '{version}'"),
                format!("Write the runtime's version as MAJOR.MINOR.PATCH under `spellings.runtime.sidecar.version` in {file}."),
            )
            .at(file),
        );
        return None;
    }
    Some((name, image, policy, version))
}

/// Put the runtime beside the engine in `pod`.
fn with_runtime(w: &mut Writer, pod: &mut Draft, (name, image, policy, _): &(String, String, String, String)) {
    w.push(pod, "pod-init-containers", &[], json!({}));
    w.set(pod, "init-container-name", &["0"], json!(name));
    w.set(pod, "init-container-image", &["0"], json!(image));
    w.set(pod, "init-container-restart-policy", &["0"], json!(policy));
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
    for c in super::CO_WRITERS {
        w.disabled(c);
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
    let runtime = if plan.graphs.is_empty() { None } else { runtime(w) };
    for g in &plan.graphs {
        write_graph(s, lock, mode, g, &plan, &frontend, runtime.as_ref(), &mut claims, w);
    }
    claim_route(s, &plan, &mut claims, w);
    claim_hand_offs(s, &plan, &mut claims, w);
    for k in &rd.keeps {
        claims.hold(w, &format!("keeps.{}.stale-at-most", k.name), "keeps.*.stale-at-most");
    }
    claims.read(w, "work");
    claims.finish(w, "a Dynamo graph has no place for it");
}

/// The frontend's environment: the router's mode, admission, and what a
/// failed hand-off between two components does.
fn frontend_env(s: &Slice, plan: &Plan, claims: &mut Claims, w: &mut Writer) -> BTreeMap<String, String> {
    let rd = s.resolved;
    let record = s.record;
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut modes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &rd.route.choosers {
        if let Some(m) = record.spelling("scorers", &c.scorer, "router-mode") {
            modes.entry(m.to_string()).or_default().push(format!("chooser '{}'", c.scorer));
            for f in claims.open(&format!("route.chooses-by.{}", c.scorer)) {
                if f.path.ends_with(".weight") {
                    claims.unrendered(w, &f.path, "Dynamo's router weighs its terms by its own cost model; a chooser's weight is not one of them");
                } else {
                    claims.read(w, &f.path);
                }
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
    env
}

#[allow(clippy::too_many_arguments)]
fn write_graph(
    s: &Slice,
    lock: &Lock,
    mode: Mode,
    g: &Graph,
    plan: &Plan,
    frontend: &BTreeMap<String, String>,
    runtime: Option<&(String, String, String, String)>,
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
    let replicas = record
        .spelling("frontend", "component", "replicas")
        .and_then(|r| r.parse::<i64>().ok())
        .unwrap_or(1);
    w.set(&mut d, "component-replicas", &[&i], json!(replicas));
    if let Some((_, _, _, version)) = runtime {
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
        if !a.files.is_empty() {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!(
                        "engine '{}' of pool '{}' is started with files ({}), and {} lists no place for them",
                        pool.engine.name,
                        pool.name,
                        a.files.iter().map(|(f, _)| f.as_str()).collect::<Vec<_>>().join(", "),
                        record.file
                    ),
                    "an object the files are kept in, mounted into the pod".to_string(),
                    String::new(),
                    "Write the settings as flags or variables, or render pool on another target.".to_string(),
                )
                .on(format!("pools.{}.settings", pool.name)),
            );
        }
        let labels = pod_labels_of(rd, lock, &pool.name, &s.wanted_pod_labels, true);
        let worker_labels = pod_labels_of(rd, lock, &pool.name, &s.wanted_pod_labels, every_pod_serves(pool));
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
            w.set(&mut d, "component-replicas", &[&i], json!(c.replicas));
            if let Some((_, _, _, version)) = runtime {
                w.set(&mut d, "component-runtime-version", &[&i], json!(version));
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
                    with_runtime(w, &mut pod, rt);
                }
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

/// The frontend's pod template: the deployment's and revision's labels, one
/// container of the record's image and name, and the frontend's environment.
fn frontend_pod(s: &Slice, lock: &Lock, env: &BTreeMap<String, String>, w: &mut Writer) -> Draft {
    let rd = s.resolved;
    let record = s.record;
    let mut pod = Draft::new();
    w.set(&mut pod, "pod-label", &[DEPLOYMENT], json!(dns(&rd.deployment, &rd.deployment, 63)));
    w.set(&mut pod, "pod-label", &[REVISION], json!(lock.short()));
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
    for (i, (name, value)) in env.iter().enumerate() {
        let i = i.to_string();
        w.push(&mut pod, "container-env", &["0"], json!({}));
        w.set(&mut pod, "env-name", &["0", &i], json!(name));
        w.set(&mut pod, "env-value", &["0", &i], json!(value));
    }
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
