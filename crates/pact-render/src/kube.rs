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
//! Configuration files a launch writes are returned to the renderer, which
//! places them where its target keeps files.

use serde_json::{Value, json};

use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};

use crate::contract::Refusal;
use crate::launch::Assembled;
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
    let args = match t.role {
        Role::Leader => &t.launch.leader,
        Role::Worker => &t.launch.workers,
    };
    if !args.is_empty() {
        w.set(&mut d, "container-args", &[c], json!(args));
    }
    for (i, (name, value)) in t.launch.env.iter().enumerate() {
        let i = i.to_string();
        w.push(&mut d, "container-env", &[c], json!({}));
        w.set(&mut d, "env-name", &[c, &i], json!(name));
        w.set(&mut d, "env-value", &[c, &i], json!(value));
    }
    for (i, port) in t.pool.engine.ports.iter().enumerate() {
        let i = i.to_string();
        w.push(&mut d, "container-ports", &[c], json!({}));
        w.set(&mut d, "port-name", &[c, &i], json!(port.name));
        w.set(&mut d, "port-number", &[c, &i], json!(port.number));
    }
    devices(w, &mut d, t);
    for p in &t.pool.engine.probes {
        let (path_slot, port_slot) = match p.name.as_str() {
            "ready" => ("container-readiness-path", "container-readiness-port"),
            "alive" => ("container-liveness-path", "container-liveness-port"),
            _ => continue,
        };
        w.set(&mut d, path_slot, &[c], json!(p.path));
        w.set(&mut d, port_slot, &[c], json!(p.port));
    }
    volumes(w, &mut d, t);
    d
}

fn devices(w: &mut Writer, d: &mut Draft, t: &PodTemplate) {
    let class_name = t
        .class
        .map(str::to_string)
        .or_else(|| t.pool.assignment.first().map(|a| a.class.clone()))
        .or_else(|| t.pool.engine.key.device_class.clone());
    let Some(class_name) = class_name else {
        return;
    };
    let Some(class) = t.rd.cluster.classes.iter().find(|c| c.name == class_name) else {
        return;
    };
    let substrate = w.substrate().map(|s| s.name.clone()).unwrap_or_default();
    let cpu = class.kind.as_deref() == Some("cpu");
    let resource = class.requested_as.get(&substrate);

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
            if let Some(cores) = class.cores.and_then(|c| u64::try_from(c).ok()) {
                let per_node = class.per_node.and_then(|n| u64::try_from(n).ok()).unwrap_or(1).max(1);
                let count = (cores * t.pool.unit.devices_per_pod.max(1) / per_node).max(1).to_string();
                w.set(d, "container-device-limit", &["0", resource], json!(count));
            }
        }
        Some(resource) => {
            let count = t.pool.unit.devices_per_pod.to_string();
            w.set(d, "container-device-limit", &["0", resource], json!(count));
        }
        None if cpu => {}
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

fn volumes(w: &mut Writer, d: &mut Draft, t: &PodTemplate) {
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
        let vi = v.to_string();
        let name = crate::names::dns(&place.name, &place.id, 63);
        w.push(d, "pod-volumes", &[], json!({}));
        w.set(d, "volume-name", &[&vi], json!(name));
        w.set(d, slot, &[&vi], value);
        w.push(d, "container-mounts", &["0"], json!({}));
        w.set(d, "mount-name", &["0", &vi], json!(name));
        let mount = if place.kind.as_deref() == Some("volume-claim") {
            format!("/mnt/{}", place.name)
        } else {
            at.clone()
        };
        w.set(d, "mount-path", &["0", &vi], json!(mount));
        v += 1;
    }
}
