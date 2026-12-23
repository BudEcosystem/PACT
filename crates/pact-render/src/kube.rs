//! **The pod template** every target that starts engines in pods shares
//! (plan §5.9).
//!
//! Generic: every path is a slot of the substrate record the target names
//! (`substrate: kubernetes` → `records/substrates/kubernetes.yaml`), and every
//! value comes from the resolved deployment — the engine's image, arguments,
//! environment, ports and probes, the devices one member uses on one machine
//! asked for by the name the device class gives this substrate
//! (`requested-as.<substrate>`), the machines of the class chosen by the
//! labels it says they carry (`node-labels:`), the cluster's storage places
//! as volumes, and the standard labels. A class whose pods nothing keeps on
//! its own machines — no labels, and no device name of its own — is refused. A target renderer builds the template here and puts
//! it under its own slot ([`crate::write::Writer::put`]).
//!
//! What else goes into a pod, each only when something asks for it:
//!
//! - the program the engine's build starts (`image.command`);
//! - the configuration files a launch writes, in a ConfigMap of the pool's own
//!   named by what it holds (so a machine still on the revision before keeps
//!   reading the files it was started with), each mounted at its path;
//! - a variable the site keeps as a secret, pointed at and never held;
//! - what the class says this system must be told (`on-system:`): the names a
//!   share of a device is asked for by, other devices, the runtime, the marks
//!   it is let past, capabilities and the user;
//! - what the member takes of its machine (`takes:`), and the most it may use;
//! - the engine's own command that waits for its calls to finish, and the time
//!   it is given (`stops-within:`);
//! - how the site fetches builds (`image-secrets:`, `image-pull:`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use pact_loader::hardware::bytes;
use pact_loader::serving::resolved::ids::hex;
use pact_loader::serving::resolved::{ClassNode, PoolNode, ProbeSpec, ResolvedDeployment, SystemNeeds};

use crate::contract::{Lock, Phase, Refusal, Slice};
use crate::launch::{Assembled, added, misplaced_file, named_files, seconds, stop_wait};
use crate::record::CANNOT_CARRY;
use crate::write::{Draft, Writer};

/// The name the engine's container is given in every pod template.
pub const CONTAINER: &str = "engine";

/// Which machine of a member the template is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The first machine, started with the launch's `leader` arguments.
    Leader,
    /// Every other machine, started with `workers`.
    Worker,
}

/// What a pod template is built from.
pub struct PodTemplate<'a> {
    pub rd: &'a ResolvedDeployment,
    pub pool: &'a PoolNode,
    pub launch: &'a Assembled,
    pub role: Role,
    /// The device class the members run on, when the renderer knows it (an
    /// assignment group); otherwise the pool's first.
    pub class: Option<&'a str>,
    /// The labels the pods carry ([`crate::names::pod_labels`]).
    pub labels: &'a [(String, String)],
}

/// The pod template of `t`, written through the substrate's slots.
pub fn pod_template(w: &mut Writer, t: &PodTemplate) -> Draft {
    let mut d = Draft::new();
    for (k, v) in t.labels {
        w.set(&mut d, "pod-label", &[k], json!(v));
    }
    w.push(&mut d, "pod-containers", &[], json!({}));
    let c = "0";
    w.set(&mut d, "container-name", &[c], json!(CONTAINER));
    match &t.pool.engine.image {
        Some(image) => {
            let reference = match &image.digest {
                Some(digest) => format!("{}@{digest}", image.reference),
                None => image.reference.clone(),
            };
            w.set(&mut d, "container-image", &[c], json!(reference));
        }
        None => w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("engine '{}' of pool '{}' names no packaged build to start", t.pool.engine.name, t.pool.name),
                "an `image:` with a `ref:` in the engine's record".to_string(),
                String::new(),
                format!("Add `image: {{ref: …}}` to engines/{}.yaml.", t.pool.engine.name),
            )
            .on(format!("pools.{}.engine", t.pool.name)),
        ),
    }
    if let Some(command) = t.pool.engine.image.as_ref().map(|i| &i.command).filter(|c| !c.is_empty()) {
        w.set(&mut d, "container-command", &[c], json!(command));
    }
    for (i, secret) in t.rd.cluster.image_secrets.iter().enumerate() {
        w.push(&mut d, "pod-image-secrets", &[], json!({}));
        w.set(&mut d, "image-secret-name", &[&i.to_string()], json!(secret));
    }
    if let Some(when) = &t.rd.cluster.image_pull {
        match w.spelling("image-pull", when, "policy") {
            Some(policy) => {
                w.set(&mut d, "container-image-pull", &[c], json!(policy));
            }
            None => unspelled(w, &format!("how builds are fetched '{when}'"), &format!("image-pull.{when}.policy")),
        }
    }
    let args = match t.role {
        Role::Leader => &t.launch.leader,
        Role::Worker => &t.launch.workers,
    };
    if !args.is_empty() {
        w.set(&mut d, "container-args", &[c], json!(args));
    }
    environment(w, &mut d, "container-env", "env", c, t.launch);
    for (i, port) in t.pool.engine.ports.iter().enumerate() {
        let i = i.to_string();
        w.push(&mut d, "container-ports", &[c], json!({}));
        w.set(&mut d, "port-name", &[c, &i], json!(port.name));
        w.set(&mut d, "port-number", &[c, &i], json!(port.number));
    }
    devices(w, &mut d, t);
    takes(w, &mut d, t);
    before_stop(w, &mut d, t);
    for p in &t.pool.engine.probes {
        probe(w, &mut d, t.pool, p);
    }
    let mut v = volumes(w, &mut d, t);
    v = files(w, &mut d, t, v);
    shared_memory(w, &mut d, t, v);
    d
}

/// Label `pod`, finished, with what it holds ([`crate::names::CONTENTS`]):
/// nothing may be written into it after.
pub fn seal(w: &mut Writer, pod: &mut Draft, rd: &ResolvedDeployment, lock: &Lock, pool: Option<&PoolNode>) {
    let contents = crate::names::contents(rd, lock, pool, &[pod.value()]);
    w.set(pod, "pod-label", &[crate::names::CONTENTS], json!(contents));
}

/// The fields of the pools this target starts that a pod holds beyond the
/// engine, its settings and its devices: what the launch's additions write,
/// what a member takes of its machine, and how it shares a device it asks a
/// share of.
pub fn writes(s: &Slice) -> BTreeSet<String> {
    let rd = s.resolved;
    let mut out = added(rd, &|p| s.starts(p));
    let system = s.substrate.map(|x| x.name.clone()).unwrap_or_default();
    for p in rd.pools.iter().filter(|p| s.starts(p)) {
        let t = &p.takes;
        let takes = [("cores", &t.cores), ("memory", &t.memory), ("shared-memory", &t.shared_memory), ("cores-at-most", &t.cores_at_most), ("memory-at-most", &t.memory_at_most)];
        if let Some(Ok(_)) = stop_wait(p) {
            out.insert(format!("pools.{}.stops-within", p.name));
        }
        out.extend(takes.iter().filter(|(_, v)| v.is_some()).map(|(leaf, _)| format!("pools.{}.takes.{leaf}", p.name)));
        let shares: Vec<bool> = p
            .assignment
            .iter()
            .filter(|g| g.share.is_some())
            .map(|g| rd.cluster.classes.iter().find(|c| c.name == g.class).is_some_and(|c| share_of(c, &system, g.share).is_some()))
            .collect();
        if !shares.is_empty() && shares.iter().all(|x| *x) {
            out.insert(format!("pools.{}.runs-on.sharing", p.name));
        }
    }
    out
}

fn unspelled(w: &mut Writer, what: &str, spelling: &str) {
    let file = w.substrate().map_or_else(|| w.record().file.clone(), |s| s.file.clone());
    w.refuse(
        Refusal::new(
            CANNOT_CARRY,
            format!("{file} spells no way to say {what}"),
            format!("`spellings.{spelling}`"),
            String::new(),
            format!("Add `spellings.{spelling}` to {file}."),
        )
        .at(file.clone()),
    );
}

/// The variables of container `c`: first those the target sets only when
/// asked, since a later one may read them, then the plain ones, then the
/// secrets. `list` is the slot of the container's list, `slots` what the
/// slots of its entries start with.
pub(crate) fn environment(w: &mut Writer, d: &mut Draft, list: &str, slots: &str, c: &str, launch: &Assembled) {
    let mut i = 0usize;
    let mut next = |w: &mut Writer, d: &mut Draft, name: &str| {
        let at = i.to_string();
        i += 1;
        w.push(d, list, &[c], json!({}));
        w.set(d, &format!("{slots}-name"), &[c, &at], json!(name));
        at
    };
    for (name, field) in &launch.asked {
        let at = next(w, d, name);
        w.set(d, &format!("{slots}-field"), &[c, &at], json!(field));
    }
    for (name, value) in &launch.env {
        let at = next(w, d, name);
        w.set(d, &format!("{slots}-value"), &[c, &at], json!(value));
    }
    for (name, (secret, key)) in &launch.secrets {
        let at = next(w, d, name);
        w.set(d, &format!("{slots}-secret"), &[c, &at], json!(secret));
        w.set(d, &format!("{slots}-secret-key"), &[c, &at], json!(key));
    }
}

/// One health question: asked at its address over HTTP, or — with no address
/// — by gRPC's own health call or by opening the port, as the port speaks.
fn probe(w: &mut Writer, d: &mut Draft, pool: &PoolNode, p: &ProbeSpec) {
    let c = "0";
    let Some(key) = w.spelling("probes", &p.name, "key") else {
        unspelled(w, &format!("the health question '{}'", p.name), &format!("probes.{}.key", p.name));
        return;
    };
    let port = pool.engine.ports.iter().find(|x| x.name == p.port);
    match port.map(|x| x.protocol.as_str()) {
        _ if !p.path.is_empty() => {
            let (path_slot, port_slot) = match p.name.as_str() {
                "ready" => ("container-readiness-path", "container-readiness-port"),
                "alive" => ("container-liveness-path", "container-liveness-port"),
                _ => ("container-startup-path", "container-startup-port"),
            };
            w.set(d, path_slot, &[c], json!(p.path));
            w.set(d, port_slot, &[c], json!(p.port));
        }
        Some("grpc") => {
            w.set(d, "container-probe-grpc-port", &[c, &key], json!(port.map(|x| x.number)));
        }
        Some("tcp") => {
            w.set(d, "container-probe-tcp-port", &[c, &key], json!(p.port));
        }
        _ => w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("engine '{}' asks its health question '{}' on port '{}' and names no address to ask", pool.engine.name, p.name, p.port),
                "a `path:`, or a port that speaks `grpc` or `tcp`".to_string(),
                String::new(),
                format!("Add `path:` to `probes.{}` in engines/{}.yaml.", p.name, pool.engine.name),
            )
            .on(format!("pools.{}.engine", pool.name)),
        ),
    }
    for (slot, value) in [
        ("container-probe-every", p.every.as_deref().map(seconds)),
        ("container-probe-timeout", p.times_out_after.as_deref().map(seconds)),
        ("container-probe-failures", p.fails_after),
        ("container-probe-delay", p.waits_first.as_deref().map(seconds)),
    ] {
        if let Some(v) = value {
            w.set(d, slot, &[c, &key], json!(v));
        }
    }
}

/// An amount of memory as the target writes one: whole GiB, MiB or bytes.
pub fn quantity(amount: &str) -> Option<String> {
    let n = bytes(amount)?;
    Some(match n {
        n if n > 0 && n % (1 << 30) == 0 => format!("{}Gi", n >> 30),
        n if n > 0 && n % (1 << 20) == 0 => format!("{}Mi", n >> 20),
        n => n.to_string(),
    })
}

/// The command that waits for the engine's calls, and the time the pod is
/// given to stop: the most that command may take, and what the engine itself
/// then takes to end (the substrate's `spellings.stops.after-the-wait`).
fn before_stop(w: &mut Writer, d: &mut Draft, t: &PodTemplate) {
    let Some((command, longest)) = &t.launch.before_stop else {
        return;
    };
    let Some(after) = w.spelling("stops", "after-the-wait", "seconds").and_then(|s| s.parse::<i64>().ok()) else {
        unspelled(w, "how long a process takes to end once its calls are done", "stops.after-the-wait.seconds");
        return;
    };
    w.set(d, "container-before-stop", &["0"], json!(command));
    w.set(d, "pod-stop-seconds", &[], json!(longest + after));
}

/// What the member sets aside of its machine, and the most it may use, by the
/// substrate's names.
fn takes(w: &mut Writer, d: &mut Draft, t: &PodTemplate) {
    let share = &t.pool.takes;
    let memory = |m: &Option<String>| m.as_deref().and_then(quantity);
    for (what, slot, value) in [
        ("cores", "container-request", share.cores.clone()),
        ("memory", "container-request", memory(&share.memory)),
        ("cores", "container-limit", share.cores_at_most.clone()),
        ("memory", "container-limit", memory(&share.memory_at_most)),
    ] {
        let Some(value) = value else { continue };
        // A processor class's cores are its devices: asked for with them,
        // which is also the most it may use unless the pool says more.
        if what == "cores" && share.cores_at_most.is_none() && class_of(t).is_some_and(|c| c.kind.as_deref() == Some("cpu")) {
            continue;
        }
        match w.spelling("takes", what, "resource") {
            Some(name) => {
                w.set(d, slot, &["0", &name], json!(value));
            }
            None => unspelled(w, &format!("the {what} a member takes"), &format!("takes.{what}.resource")),
        }
    }
}

/// The class the template's members run on.
fn class_of<'a>(t: &PodTemplate<'a>) -> Option<&'a ClassNode> {
    let name = t
        .class
        .map(str::to_string)
        .or_else(|| t.pool.assignment.first().map(|a| a.class.clone()))
        .or_else(|| t.pool.engine.key.device_class.clone())?;
    t.rd.cluster.classes.iter().find(|c| c.name == name)
}

/// What a share of one device of `class` is asked for by on `system`: each
/// name with its amount. `None` where the class names nothing for its memory,
/// or its memory is not known.
fn share_of(class: &ClassNode, system: &str, share: Option<f64>) -> Option<Vec<(String, String)>> {
    let (share, needs) = (share?, class.on_system.get(system)?);
    let percent = || ((share * 100.0).round() as i64).max(1).to_string();
    let memory = match needs.share_memory_in.as_str() {
        "percent" => percent(),
        unit => {
            let held = bytes(class.memory.as_deref()?)? as f64 * share;
            let one = bytes(&format!("1 {unit}"))? as f64;
            ((held / one).floor() as i64).max(1).to_string()
        }
    };
    let mut out = vec![(needs.share_memory_as.clone()?, memory)];
    out.extend(needs.share_compute_as.clone().map(|n| (n, percent())));
    Some(out)
}

/// What the class says this system must be told beside the devices' name.
fn system_needs(w: &mut Writer, d: &mut Draft, needs: &SystemNeeds) {
    let c = "0";
    for (name, count) in &needs.also_asks_for {
        w.set(d, "container-device-limit", &[c, name], json!(count));
    }
    if let Some(r) = &needs.runtime_class {
        w.set(d, "pod-runtime-class", &[], json!(r));
    }
    for (i, t) in needs.tolerates.iter().enumerate() {
        let i = i.to_string();
        w.push(d, "pod-tolerations", &[], json!({}));
        w.set(d, "toleration-key", &[&i], json!(t.key));
        let matching = if t.value.is_some() { "one" } else { "any" };
        match w.spelling("tolerations", matching, "operator") {
            Some(op) => {
                w.set(d, "toleration-operator", &[&i], json!(op));
            }
            None => unspelled(w, &format!("a mark of {matching} value"), &format!("tolerations.{matching}.operator")),
        }
        if let Some(v) = &t.value {
            w.set(d, "toleration-value", &[&i], json!(v));
        }
        if let Some(e) = &t.effect {
            w.set(d, "toleration-effect", &[&i], json!(e));
        }
    }
    if !needs.capabilities.is_empty() {
        w.set(d, "container-capabilities", &[c], json!(needs.capabilities));
    }
    if let Some(u) = needs.runs_as {
        w.set(d, "container-user", &[c], json!(u));
    }
}

fn devices(w: &mut Writer, d: &mut Draft, t: &PodTemplate) {
    let Some(class) = class_of(t) else {
        return;
    };
    let class_name = class.name.clone();
    let substrate = w.substrate().map(|s| s.name.clone()).unwrap_or_default();
    let cpu = class.kind.as_deref() == Some("cpu");
    let resource = class.requested_as.get(&substrate);

    let share = t.pool.assignment.iter().find(|g| g.class == class.name).and_then(|g| g.share);
    if share.is_some() {
        let asked = share_of(class, &substrate, share);
        w.share(&t.pool.name, asked.is_some());
        for (name, amount) in asked.unwrap_or_default() {
            w.set(d, "container-device-limit", &["0", &name], json!(amount));
        }
    }
    if let Some(needs) = class.on_system.get(&substrate) {
        system_needs(w, d, needs);
    }

    // Where the pods may go: the machines of the class, by their labels. A
    // class with none is kept apart only by the name its devices are asked
    // for by, when no other class of the cluster shares it.
    for (k, v) in &class.node_labels {
        w.set(d, "pod-node-selector", &[k], json!(v));
    }
    if class.node_labels.is_empty() {
        let sharing: Vec<String> = t
            .rd
            .cluster
            .classes
            .iter()
            .filter(|c| c.name != class.name && resource.is_some() && c.requested_as.get(&substrate) == resource)
            .map(|c| format!("'{}'", c.name))
            .collect();
        let why = if cpu || resource.is_none() {
            Some(format!("it is asked for by no device name on '{substrate}', so any machine of the cluster would do"))
        } else if !sharing.is_empty() {
            Some(format!("its devices are asked for as '{}', as {} are, so a machine of either class would do", resource.map(String::as_str).unwrap_or_default(), sharing.join(", ")))
        } else {
            None
        };
        if let Some(why) = why {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("nothing keeps the pods of pool '{}' on machines of class '{class_name}' of cluster '{}': {why}", t.pool.name, t.rd.cluster.name),
                    "the labels the machines of the class carry (`node-labels:` on the class), to place the pods by".to_string(),
                    format!("class '{class_name}' gives no `node-labels:`"),
                    format!("Add `node-labels:` to device class '{class_name}' in clusters/{}/cluster.yaml.", t.rd.cluster.name),
                )
                .on(format!("pools.{}.runs-on.devices", t.pool.name)),
            );
        }
    }

    // What each pod asks for: its share of the member's devices (or cores),
    // by the name the class gives this substrate.
    match resource {
        // A processor class's member asks for the cores of the share of a
        // machine it holds.
        Some(resource) if cpu => {
            if let Some(cores) = &t.pool.takes.cores {
                w.set(d, "container-device-limit", &["0", resource], json!(cores));
            } else if let Some(cores) = class.cores.and_then(|c| u64::try_from(c).ok()) {
                let per_node = class.per_node.and_then(|n| u64::try_from(n).ok()).unwrap_or(1).max(1);
                let count = (cores * t.pool.unit.devices_per_pod.max(1) / per_node).max(1).to_string();
                w.set(d, "container-device-limit", &["0", resource], json!(count));
            }
        }
        Some(resource) => {
            let count = t.pool.unit.devices_per_pod.to_string();
            w.set(d, "container-device-limit", &["0", resource], json!(count));
        }
        None if cpu => {
            if let (Some(cores), Some(name)) = (&t.pool.takes.cores, w.spelling("takes", "cores", "resource")) {
                w.set(d, "container-request", &["0", &name], json!(cores));
            }
        }
        None => w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!(
                    "device class '{class_name}' of cluster '{}' gives no name '{substrate}' asks for it by",
                    t.rd.cluster.name
                ),
                format!("`requested-as: {{{substrate}: <its name for the device>}}` on the class"),
                format!(
                    "it gives names for {}",
                    if class.requested_as.is_empty() {
                        "no system".to_string()
                    } else {
                        class.requested_as.keys().cloned().collect::<Vec<_>>().join(", ")
                    }
                ),
                format!("Add `requested-as:` with a `{substrate}:` line to device class '{class_name}' in clusters/{}/cluster.yaml.", t.rd.cluster.name),
            )
            .on(format!("pools.{}.runs-on", t.pool.name)),
        ),
    }
}

/// One volume and where the engine reads it, at place `v` of each list. The
/// caller says what it is of.
fn mounted(w: &mut Writer, d: &mut Draft, v: usize, name: &str, path: &str) -> String {
    let vi = v.to_string();
    w.push(d, "pod-volumes", &[], json!({}));
    w.set(d, "volume-name", &[&vi], json!(name));
    w.push(d, "container-mounts", &["0"], json!({}));
    w.set(d, "mount-name", &["0", &vi], json!(name));
    w.set(d, "mount-path", &["0", &vi], json!(path));
    vi
}

/// A ConfigMap of `data` for `pool` (or the deployment), named by what it
/// holds, written once however many pods read it. Its name.
pub fn config_map(w: &mut Writer, rd: &ResolvedDeployment, pool: Option<&str>, what: &str, labels: &[(String, String)], data: &BTreeMap<String, String>) -> String {
    let held = serde_json::to_string(data).unwrap_or_default();
    let name = crate::names::object_name(w.record(), &rd.deployment, pool, Some(&format!("{what}-{}", &hex(held.as_bytes())[..8])));
    if w.has_object("config-map", &name) {
        return name;
    }
    let mut m = w.draft("config-map", &name);
    for (k, v) in labels {
        w.set(&mut m, "config-map-label", &[k], json!(v));
    }
    for (file, text) in data {
        w.set(&mut m, "config-map-data", &[file], json!(text));
    }
    let id = w.finish(m, "config-map", &name, &format!("configmap-{name}.yaml"));
    w.op(&id, Phase::Build, Vec::new());
    name
}

/// The configuration files the launch writes, each mounted alone at its path.
/// The number of volumes after them, given `v` before.
fn files(w: &mut Writer, d: &mut Draft, t: &PodTemplate, v: usize) -> usize {
    if t.launch.files.is_empty() {
        return v;
    }
    let named = match named_files(t.launch) {
        Ok(named) => named,
        Err(file) => {
            w.refuse(misplaced_file(t.pool, &file));
            return v;
        }
    };
    let data: BTreeMap<String, String> = named.iter().map(|(name, _, text)| (name.clone(), text.clone())).collect();
    // The labels that name it are the deployment's and pool's own: a label
    // another target asked for is for pods.
    let labels: Vec<(String, String)> = t.labels.iter().filter(|(k, _)| k.starts_with("pact/")).cloned().collect();
    let name = config_map(w, t.rd, Some(&t.pool.name), "files", &labels, &data);
    let vi = v.to_string();
    w.push(d, "pod-volumes", &[], json!({}));
    w.set(d, "volume-name", &[&vi], json!("pact-files"));
    w.set(d, "volume-config-map", &[&vi], json!(name));
    for (n, (key, file, _)) in named.iter().enumerate() {
        let m = (v + n).to_string();
        w.push(d, "container-mounts", &["0"], json!({}));
        w.set(d, "mount-name", &["0", &m], json!("pact-files"));
        w.set(d, "mount-path", &["0", &m], json!(file));
        w.set(d, "mount-sub-path", &["0", &m], json!(key));
    }
    // Volumes and mounts are counted apart from here on.
    v + 1
}

/// The memory the member's processes share, as a volume in memory — unless
/// the target has a place of its own for it.
fn shared_memory(w: &mut Writer, d: &mut Draft, t: &PodTemplate, v: usize) {
    if w.record().slots.contains_key("component-shared-memory") {
        return;
    }
    let Some(size) = t.pool.takes.shared_memory.as_deref().and_then(quantity) else {
        return;
    };
    let (Some(path), Some(medium)) = (w.spelling("takes", "shared-memory", "path"), w.spelling("takes", "shared-memory", "medium")) else {
        unspelled(w, "the shared memory a member takes", "takes.shared-memory");
        return;
    };
    let mounts = v + t.launch.files.len().saturating_sub(1);
    let vi = v.to_string();
    let mi = mounts.to_string();
    w.push(d, "pod-volumes", &[], json!({}));
    w.set(d, "volume-name", &[&vi], json!("pact-shared-memory"));
    w.set(d, "volume-memory-medium", &[&vi], json!(medium));
    w.set(d, "volume-memory-size", &[&vi], json!(size));
    w.push(d, "container-mounts", &["0"], json!({}));
    w.set(d, "mount-name", &["0", &mi], json!("pact-shared-memory"));
    w.set(d, "mount-path", &["0", &mi], json!(path));
}

/// The cluster's storage places. How many volumes there are now.
fn volumes(w: &mut Writer, d: &mut Draft, t: &PodTemplate) -> usize {
    let mut v = 0usize;
    for place in &t.rd.cluster.storage {
        let Some(at) = &place.at else {
            continue;
        };
        let (slot, value) = match place.kind.as_deref() {
            Some("volume-claim") => ("volume-claim", Value::String(at.clone())),
            Some("shared-filesystem" | "local-disk") => ("volume-host-path", Value::String(at.clone())),
            _ => continue,
        };
        let name = crate::names::dns(&place.name, &place.id, 63);
        let mount = if place.kind.as_deref() == Some("volume-claim") {
            format!("/mnt/{}", place.name)
        } else {
            at.clone()
        };
        let vi = mounted(w, d, v, &name, &mount);
        w.set(d, slot, &[&vi], value);
        v += 1;
    }
    v
}
