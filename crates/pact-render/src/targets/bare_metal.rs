//! **Bare metal** (docs/102 §6.7, §9.3): machines the site runs itself, each
//! engine process a service of the machine's own service manager.
//!
//! What it writes, all of it text:
//!
//! - **One service unit per placed instance.** Every (pool, device-class
//!   group, replica, member, machine rank) is placed onto the cluster's probed
//!   machines (`clusters/<c>/probed.yaml` `machines:`) first-fit, in machine
//!   name order, holding each machine's device count per class. The ranks of
//!   one unit bind to each other (one failure domain), and start in the
//!   engine's `start-order`. With no probed machines the render is refused,
//!   naming the file.
//! - **One environment file per instance**, holding the engine's environment
//!   and the launch variables that instance is given: a dynamic variable is
//!   written as the record supplies it (a reference the unit's command line
//!   expands) and its value is computed here from the placement; a static one
//!   is a literal of the unit's layout.
//! - **CPU affinity** from the device class's `cores` and `numa-nodes`, where
//!   the record spells a directive for it.
//! - **An endpoints file** for discovery, in the picker's file format, with
//!   the probed addresses.
//!
//! Every directive, file name and command prefix is a slot of the record
//! (`records/render-targets/bare-metal.yaml`); nothing here spells one.
//!
//! The first half of this file is shared with the batch-scheduler renderer
//! (the sibling module of this one): placement, the endpoints file, the
//! label header, the `$((` guard, and the accounting of every field the
//! target was given.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{FieldFact, MachineNode, PoolNode, ResolvedDeployment};
use serde_json::{Value, json};

use crate::contract::{Body, Description, Lock, Mode, Object, ObservedSlice, ObservedUnit, Phase, Piece, Refusal, Renderer, Slice};
use crate::harness::{THIN_PIECE, UNRENDERABLE, carriers, piece_carries};
use crate::launch::{self, Assembled, NOT_SUPPLIED};
use crate::names;
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::{Draft, Writer};

// ---------------------------------------------------------------------------
// Shared with the batch-scheduler renderer.

/// The rule a record line (or a launch) computing with `$((` is refused
/// under: a launch variable is a reference or a literal, never arithmetic
/// (docs/102 §4.5, §15 test 31).
pub const ARITHMETIC: &str = "serving/launch-arithmetic-in-a-record";

/// The rule a process with no machine to run on is refused under.
pub const NO_MACHINE: &str = "serving/a-unit-with-no-machine-to-run-on";

/// Header labels beside the four standard ones.
pub(crate) const REPLICA: &str = "pact/replica";
pub(crate) const MEMBER: &str = "pact/member";
pub(crate) const RANK: &str = "pact/rank";

/// What a launch never holds.
const ARITHMETIC_MARK: &str = "$((";

/// One device-class group of one pool, as it is rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Group {
    pub class: String,
    /// The count, fixed at `at-least`.
    pub replicas: u64,
    /// Whether the pool has more than one group (names then carry the class).
    pub several: bool,
}

fn whole(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// The device-class groups of `pool`: its assignment's, or one group on the
/// class its capability key names.
pub(crate) fn groups(rd: &ResolvedDeployment, pool: &PoolNode) -> Vec<Group> {
    let at_least = pool.replicas.as_ref().and_then(|r| r.at_least).map_or(1, whole);
    if !pool.assignment.is_empty() {
        let several = pool.assignment.len() > 1;
        return pool
            .assignment
            .iter()
            .map(|g| Group {
                class: g.class.clone(),
                replicas: g.members_at_least.map_or(at_least, whole),
                several,
            })
            .collect();
    }
    let class = pool
        .engine
        .key
        .device_class
        .clone()
        .or_else(|| rd.cluster.classes.first().map(|c| c.name.clone()))
        .unwrap_or_default();
    vec![Group {
        class,
        replicas: at_least,
        several: false,
    }]
}

/// One member of a unit, with the pool as that member is laid out (its
/// machines, devices and axes), so the launch's static variables are the
/// member's own.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    /// `None` for a unit of one member.
    pub member: Option<String>,
    pub pool: PoolNode,
}

/// The members of `pool`'s unit, in id order; one part for a unit of one.
pub(crate) fn parts(pool: &PoolNode) -> Vec<Part> {
    let laid_out = |m: &pact_loader::serving::resolved::MemberNode| {
        let mut p = pool.clone();
        if m.pods > 0 {
            p.unit.pods = m.pods;
        }
        if m.devices_per_pod > 0 {
            p.unit.devices_per_pod = m.devices_per_pod;
        }
        if !m.parallel.is_empty() {
            p.unit.parallel = m.parallel.clone();
        }
        p.unit.members.clear();
        p
    };
    match pool.unit.members.as_slice() {
        [] => vec![Part {
            member: None,
            pool: pool.clone(),
        }],
        [one] => vec![Part { member: None, pool: laid_out(one) }],
        many => many
            .iter()
            .map(|m| Part {
                member: Some(m.name.clone()),
                pool: laid_out(m),
            })
            .collect(),
    }
}

/// The machines one replica of a part spans.
pub(crate) fn pods(part: &Part) -> u64 {
    part.pool.unit.pods.max(1)
}

/// The name of an object for one replica (and member, and rank) of a group
/// of `pool`: the class only when the pool has several groups, the replica
/// only when there are several, the member only in a unit of several.
pub(crate) fn instance_name(record: &TargetRecord, d: &str, pool: &str, g: &Group, replica: u64, member: Option<&str>, rank: Option<u64>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if g.several {
        parts.push(g.class.clone());
    }
    if g.replicas > 1 {
        parts.push(replica.to_string());
    }
    if let Some(m) = member {
        parts.push(m.to_string());
    }
    if let Some(r) = rank {
        parts.push(format!("rank{r}"));
    }
    let suffix = parts.join("-");
    names::object_name(record, d, Some(pool), (!suffix.is_empty()).then_some(suffix.as_str()))
}

/// One process placed on one machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placed {
    pub pool: String,
    pub class: String,
    pub replica: u64,
    pub member: Option<String>,
    pub rank: u64,
    pub machine: String,
    pub address: Option<String>,
    /// The first of its devices on the machine.
    pub first_device: u64,
    pub devices: u64,
    /// How many devices of its class the machine has.
    pub machine_devices: u64,
}

fn capacity(rd: &ResolvedDeployment, m: &MachineNode) -> u64 {
    m.devices.map(whole).unwrap_or_else(|| {
        let class = m.class.as_deref().and_then(|c| rd.cluster.classes.iter().find(|k| k.name == c));
        class.and_then(|c| c.per_node).map_or(0, whole)
    })
}

fn probed_file(rd: &ResolvedDeployment) -> String {
    format!("clusters/{}/probed.yaml", rd.cluster.name)
}

/// Every process of `pools`, placed first-fit onto the probed machines in
/// name order, each machine holding its device count per class and each of
/// its ports once: every process listens on its engine's `ports:` on the
/// machine's own network, so two processes of this deployment that listen on
/// one port never share a machine. Nothing here knows what another
/// deployment placed: the target's record says so in `loses:`. Refused, naming `probed.yaml`, when the cluster lists no
/// machines, and naming the process (and the ports, when they are why) when
/// no machine has room for it.
pub(crate) fn place(rd: &ResolvedDeployment, pools: &[&PoolNode], why: &str) -> Result<Vec<Placed>, Box<Refusal>> {
    let c = &rd.cluster.name;
    let probed = probed_file(rd);
    if rd.cluster.machines.is_empty() {
        return Err(Box::new(Refusal::new(
            NO_MACHINE,
            format!("cluster '{c}' lists no machines in {probed}, and {why}"),
            "the site's machines, each with its address, device class and device count, under `machines:` in that file".to_string(),
            format!("{probed} lists none"),
            format!("Probe the machines of cluster '{c}' and write them under `machines:` in {probed}."),
        )
        .at(format!("clusters/{c}/cluster.yaml"))));
    }
    let mut machines: Vec<&MachineNode> = rd.cluster.machines.iter().collect();
    machines.sort_by(|a, b| a.name.cmp(&b.name));
    let mut used: BTreeMap<&str, u64> = BTreeMap::new();
    let mut listening: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
    let mut out = Vec::new();
    for pool in pools {
        let ports: BTreeSet<i64> = pool.engine.ports.iter().map(|p| p.number).collect();
        for g in groups(rd, pool) {
            for replica in 0..g.replicas {
                for part in parts(pool) {
                    let need = part.pool.unit.devices_per_pod.max(1);
                    for rank in 0..pods(&part) {
                        let free_devices = |m: &MachineNode, used: &BTreeMap<&str, u64>| capacity(rd, m).saturating_sub(used.get(m.name.as_str()).copied().unwrap_or(0));
                        let roomy = |m: &&&MachineNode| m.class.as_deref() == Some(g.class.as_str()) && free_devices(m, &used) >= need;
                        let quiet = |m: &&&MachineNode| listening.get(m.name.as_str()).is_none_or(|l| l.is_disjoint(&ports));
                        let fits = machines.iter().find(|m| roomy(m) && quiet(m));
                        let Some(m) = fits else {
                            let free: Vec<String> = machines
                                .iter()
                                .filter(|m| m.class.as_deref() == Some(g.class.as_str()))
                                .map(|m| {
                                    let taken: Vec<String> = listening.get(m.name.as_str()).map(|l| l.intersection(&ports).map(i64::to_string).collect()).unwrap_or_default();
                                    let ports = if taken.is_empty() { String::new() } else { format!(", port(s) {} taken", taken.join(", ")) };
                                    format!("{} {} of {}{ports}", m.name, free_devices(m, &used), capacity(rd, m))
                                })
                                .collect();
                            let member = part.member.as_ref().map(|m| format!(" of member '{m}'")).unwrap_or_default();
                            let by_ports = machines.iter().any(|m| roomy(&m));
                            let shown: Vec<String> = ports.iter().map(i64::to_string).collect();
                            return Err(Box::new(Refusal::new(
                                NO_MACHINE,
                                format!(
                                    "machine rank {rank}{member} of replica {replica} of pool '{}' needs {need} free '{}' device(s) on one machine{}, and no machine of cluster '{c}' has them",
                                    pool.name,
                                    g.class,
                                    if by_ports { format!(" where nothing else listens on its port(s) {}", shown.join(", ")) } else { String::new() }
                                ),
                                format!("a machine of class '{}' in {probed} with {need} device(s) free", g.class),
                                if free.is_empty() {
                                    format!("{probed} lists no machine of class '{}'", g.class)
                                } else {
                                    format!("free devices: {}", free.join(", "))
                                },
                                format!("Probe more machines into {probed}, or lower `replicas.pools.{}.at-least`.", pool.name),
                            )
                            .on(format!("pools.{}.unit", pool.name))));
                        };
                        listening.entry(m.name.as_str()).or_default().extend(ports.iter().copied());
                        let taken = used.entry(m.name.as_str()).or_insert(0);
                        out.push(Placed {
                            pool: pool.name.clone(),
                            class: g.class.clone(),
                            replica,
                            member: part.member.clone(),
                            rank,
                            machine: m.name.clone(),
                            address: m.address.clone(),
                            first_device: *taken,
                            devices: need,
                            machine_devices: capacity(rd, m),
                        });
                        *taken += need;
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Where one process of `pool` was placed.
pub(crate) fn placed_at<'p>(placed: &'p [Placed], pool: &str, class: &str, replica: u64, member: Option<&str>, rank: u64) -> Option<&'p Placed> {
    placed
        .iter()
        .find(|p| p.pool == pool && p.class == class && p.replica == replica && p.member.as_deref() == member && p.rank == rank)
}

/// The rule a value that would write a second line of a script or a service
/// unit is refused under.
pub const TWO_LINES: &str = "serving/a-value-that-would-write-a-second-line";

/// Whether `text` holds a character that ends a line or is not written:
/// what follows it would be read as a line of its own.
fn breaks_a_line(text: &str) -> bool {
    text.chars().any(|c| c.is_control() && c != '\t')
}

/// Write one line of a text object through slot `slot`. A value (or a key)
/// that would end the line is refused: what follows a line break in a script
/// or a unit file is run, or read as a setting, on its own.
pub(crate) fn put(w: &mut Writer, out: &mut String, slot: &str, keys: &[&str], value: &str) {
    if let Some(bad) = keys.iter().copied().chain([value]).find(|t| breaks_a_line(t)) {
        let target = w.target().to_string();
        let named = keys.first().filter(|k| !breaks_a_line(k)).map(|k| format!(" for '{k}'")).unwrap_or_default();
        w.refuse(Refusal::new(
            TWO_LINES,
            format!("the '{slot}' line{named} of {target} would hold {bad:?}, which breaks it in two"),
            "a value written on one line".to_string(),
            "a line of a start script or a service unit ends at a line break, and what follows is read as another".to_string(),
            "Take the line break (or other control character) out of the value in the deployment or in the engine's record.".to_string(),
        ));
        return;
    }
    if let Some(line) = w.line(slot, keys, value) {
        out.push_str(&line);
        out.push('\n');
    }
}

/// The header of a text object: the labels that tie it to its deployment,
/// pool, unit and revision, the fence generation when the planner set one
/// (`pact/generation`, docs/102 §8.7 rule 3; `pact render` never sets it), and
/// the extra ones given.
pub(crate) fn header(w: &mut Writer, out: &mut String, rd: &ResolvedDeployment, lock: &Lock, pool: &PoolNode, extra: &[(&str, String)]) {
    let mut labels: Vec<(&str, String)> = vec![
        (names::DEPLOYMENT, rd.deployment.clone()),
        (names::POOL, pool.name.clone()),
        (names::UNIT, pool.unit.id.clone()),
    ];
    labels.extend(names::stamp(rd, lock));
    labels.extend(extra.iter().cloned());
    for (k, v) in labels {
        put(w, out, "label", &[k], &v);
    }
}

/// Refuse every line of the record that computes with `$((`. `true` when
/// one did.
pub(crate) fn arithmetic_in_record(w: &mut Writer, record: &TargetRecord) -> bool {
    let mut found = Vec::new();
    for (name, alts) in &record.slots {
        for a in alts {
            if a.path.contains(ARITHMETIC_MARK) || a.within.as_deref().is_some_and(|x| x.contains(ARITHMETIC_MARK)) {
                found.push((format!("slot '{name}'"), a.path.clone()));
            }
        }
    }
    for (name, s) in &record.supplies {
        if s.reads_as.contains(ARITHMETIC_MARK) {
            found.push((format!("supplied variable '{name}'"), s.reads_as.clone()));
        }
    }
    for (name, l) in &record.limits {
        if l.value.as_deref().is_some_and(|v| v.contains(ARITHMETIC_MARK)) {
            found.push((format!("limit '{name}'"), l.value.clone().unwrap_or_default()));
        }
    }
    for (what, line) in &found {
        w.refuse(
            Refusal::new(
                ARITHMETIC,
                format!("{what} of {} computes with `$((`: {line}", record.file),
                "a launch that names the target's own variables or the compiler's literals, never arithmetic (docs/102 §4.5)".to_string(),
                "arithmetic in a launch is worked out on the machine, where nothing checks it".to_string(),
                format!("Write {what} in {} without `$((`: a value the launch needs is a launch variable the target supplies or a literal the compiler computes.", record.file),
            )
            .at(record.file.clone()),
        );
    }
    !found.is_empty()
}

/// Write a text object, unless it holds `$((`, which is refused.
pub(crate) fn emit(w: &mut Writer, object: &str, name: &str, file: &str, media_type: &str, text: String) -> Option<String> {
    if text.contains(ARITHMETIC_MARK) {
        let record = w.record().file.clone();
        w.refuse(
            Refusal::new(
                ARITHMETIC,
                format!("the {object} '{name}' would compute with `$((`"),
                "a launch of references and literals, never arithmetic (docs/102 §4.5)".to_string(),
                "a line of the engine's launch or of the target's record holds `$((`".to_string(),
                format!("Write the engine's `launch:` and {record} without `$((`."),
            )
            .at(record),
        );
        return None;
    }
    Some(w.text(object, name, file, media_type, text))
}

/// The files a launch writes, by the name each is kept under; refused where
/// one has no whole path, and where the launch takes a variable the site keeps
/// as a secret: a machine of the site's own has no store this renders into.
pub(crate) fn launch_files(w: &mut Writer, pool: &PoolNode, a: &Assembled) -> Vec<(String, String, String)> {
    if let Some((name, (secret, key))) = a.secrets.iter().next() {
        let target = w.target().to_string();
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("engine '{}' of pool '{}' reads '{name}' from the secret '{secret}' ('{key}'), and {target} keeps no secrets", pool.engine.name, pool.name),
                "a target that points a variable at a secret it holds".to_string(),
                "writing it here would put its value, or an empty one, into a file".to_string(),
                format!("Render pool '{}' on another target, or take '{name}' out of `env:` in engines/{}.yaml and set it on the machines.", pool.name, pool.engine.name),
            )
            .on(format!("pools.{}.engine", pool.name)),
        );
    }
    launch::named_files(a).unwrap_or_else(|file| {
        w.refuse(launch::misplaced_file(pool, &file));
        Vec::new()
    })
}

/// The engine's image as a reference a container runner takes; refused when
/// the engine names none, and when the reference holds a character no image
/// reference has: it goes into a command line as it stands.
pub(crate) fn image(w: &mut Writer, pool: &PoolNode) -> Option<String> {
    if let Some(i) = &pool.engine.image {
        let plain = |t: &str| t.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@+".contains(c));
        if let Some(bad) = [Some(&i.reference), i.digest.as_ref()].into_iter().flatten().find(|t| !plain(t)) {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("engine '{}' of pool '{}' names the image {bad:?}, which is no image reference", pool.engine.name, pool.name),
                    "letters, digits and `-_./:@+` alone in `image.ref` and `image.digest`".to_string(),
                    format!("engines/{}.yaml writes {bad:?}", pool.engine.name),
                    format!("Write the image as its registry names it in engines/{}.yaml.", pool.engine.name),
                )
                .on(format!("pools.{}.engine", pool.name)),
            );
            return None;
        }
    }
    match &pool.engine.image {
        Some(i) => Some(match &i.digest {
            Some(d) => format!("{}@{d}", i.reference),
            None => i.reference.clone(),
        }),
        None => {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("engine '{}' of pool '{}' names no image to run", pool.engine.name, pool.name),
                    "`image.ref` in the engine's record".to_string(),
                    "the engine record has no `image:`".to_string(),
                    format!("Add `image: {{ref: ...}}` to engines/{}.yaml.", pool.engine.name),
                )
                .on(format!("pools.{}.engine", pool.name)),
            );
            None
        }
    }
}

/// The launch variables a launch uses, by kernel name, as the record
/// supplies them: those a process reads from its environment (`$…`). One
/// the record supplies as a literal is plain text in the launch.
pub(crate) fn supplied_used<'r>(record: &'r TargetRecord, a: &Assembled, leader: bool) -> Vec<(&'r str, &'r str)> {
    let args = if leader { &a.leader } else { &a.workers };
    record
        .supplies
        .iter()
        .filter(|(_, s)| s.reads_as.contains('$') && (args.contains(&s.reads_as) || a.env.values().any(|x| *x == s.reads_as)))
        .map(|(k, s)| (k.as_str(), s.reads_as.as_str()))
        .collect()
}

/// One entry of the endpoints file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub name: String,
    pub pool: String,
    pub machine: String,
    pub address: Option<String>,
    pub port: i64,
}

/// Whether every machine of a member answers calls, not its first alone.
fn serves_from_every_rank(pool: &PoolNode) -> bool {
    pool.engine.launch.as_ref().is_some_and(|l| l.serves_from == "every-rank")
}

/// The endpoints of every placed process that serves a pool's api: the
/// first machine of each replica (or every machine, for an engine that
/// serves from every rank).
pub(crate) fn endpoints(record: &TargetRecord, rd: &ResolvedDeployment, pools: &[&PoolNode], placed: &[Placed]) -> Vec<Endpoint> {
    let mut out = Vec::new();
    for pool in pools {
        let Some(port) = pool.engine.ports.iter().find(|p| p.serves.iter().any(|s| s == "api")) else {
            continue;
        };
        let every_rank = serves_from_every_rank(pool);
        for g in groups(rd, pool) {
            for replica in 0..g.replicas {
                let ps = parts(pool);
                let serving: Vec<&Part> = if every_rank { ps.iter().collect() } else { ps.iter().take(1).collect() };
                for part in serving {
                    let ranks = if every_rank { pods(part) } else { 1 };
                    for rank in 0..ranks {
                        let Some(at) = placed_at(placed, &pool.name, &g.class, replica, part.member.as_deref(), rank) else {
                            continue;
                        };
                        let shown_rank = (every_rank && pods(part) > 1).then_some(rank);
                        out.push(Endpoint {
                            name: instance_name(record, &rd.deployment, &pool.name, &g, replica, part.member.as_deref(), shown_rank),
                            pool: pool.name.clone(),
                            machine: at.machine.clone(),
                            address: at.address.clone(),
                            port: port.number,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Write the endpoints file (the picker's file-discovery format) through the
/// record's `endpoint-*` slots. Its op sends traffic: `shift`.
pub(crate) fn write_endpoints(w: &mut Writer, rd: &ResolvedDeployment, lock: &Lock, list: &[Endpoint]) {
    if list.is_empty() {
        return;
    }
    let mut d = Draft::new();
    for (i, e) in list.iter().enumerate() {
        let i = i.to_string();
        let Some(address) = &e.address else {
            w.refuse(
                Refusal::new(
                    NO_MACHINE,
                    format!("machine '{}' serves pool '{}' and has no address in {}", e.machine, e.pool, probed_file(rd)),
                    "an address for every probed machine an endpoint is on".to_string(),
                    format!("machine '{}' has none", e.machine),
                    format!("Write `address:` for machine '{}' in {}.", e.machine, probed_file(rd)),
                )
                .at(format!("clusters/{}/cluster.yaml", rd.cluster.name)),
            );
            continue;
        };
        w.set(&mut d, "endpoint-name", &[&i], json!(e.name));
        w.set(&mut d, "endpoint-address", &[&i], json!(address));
        w.set(&mut d, "endpoint-port", &[&i], json!(e.port.to_string()));
        let stamp = names::stamp(rd, lock).into_iter().map(|(k, v)| (k.to_string(), v));
        for (k, v) in names::pod_labels(rd, &e.pool, &[]).into_iter().chain(stamp) {
            w.set(&mut d, "endpoint-label", &[&i, &k], json!(v));
        }
    }
    let name = names::object_name(w.record(), &rd.deployment, None, Some("endpoints"));
    let id = w.finish(d, "endpoints", &name, &format!("{name}.yaml"));
    w.op(&id, Phase::Shift, Vec::new());
}

/// How a target reads one field it was given.
pub(crate) enum Reading {
    /// Its objects hold it.
    Read,
    /// They do not, and why.
    Leave(String),
}

fn work_pools<'a>(rd: &'a ResolvedDeployment, rendered: &BTreeSet<&str>, work: &str) -> Vec<&'a str> {
    rd.work(work)
        .map(|w| w.pools.iter().map(String::as_str).filter(|p| rendered.contains(p)).collect())
        .unwrap_or_default()
}

/// The reading both text targets share: pools by what the launch writes,
/// works by the pools that run them, the count at `at-least`, and the route
/// as far as one pool (or the endpoints file) holds it.
fn common_reading(s: &Slice, f: &FieldFact) -> Reading {
    let (rd, target) = (s.resolved, s.target);
    let rendered: BTreeSet<&str> = rd.pools.iter().filter(|p| s.starts(p)).map(|p| p.name.as_str()).collect();
    if launch::added(rd, &|p| s.starts(p)).contains(&f.path) {
        return Reading::Read;
    }
    if let Some(why) = launch::not_added(rd, &f.path) {
        return Reading::Leave(why.to_string());
    }
    let segs: Vec<&str> = f.path.split('.').collect();
    match segs.as_slice() {
        ["pools", p, rest @ ..] => {
            let Some(pool) = rd.pool(p).filter(|x| !x.outside) else {
                return Reading::Leave(format!("pool '{p}' runs outside {target}"));
            };
            let a = launch::assemble(rd, pool, s.record, None);
            if let Some(why) = a.unwritten(&rest.join(".")) {
                return Reading::Leave(why.to_string());
            }
            match rest {
                ["engine" | "models" | "runs" | "can-run", ..] | ["unit", ..] | ["runs-on", "devices", ..] => Reading::Read,
                ["settings"] => Reading::Read,
                ["settings", ..] => {
                    let neutral = rest[1..].join(".");
                    match pool.engine.settings.iter().find(|s| neutral == s.neutral || neutral.starts_with(&format!("{}.", s.neutral))) {
                        Some(s) if s.name.is_some() || s.writes.is_some() => Reading::Read,
                        _ => Reading::Leave(format!("engine '{}' spells no argument for setting '{neutral}'", pool.engine.name)),
                    }
                }
                ["precision"] if f.value.as_str() == Some("checkpoint") => Reading::Read,
                ["precision", ..] => Reading::Leave(format!("no argument of engine '{}''s launch writes a precision", pool.engine.name)),
                _ => Reading::Leave(format!("the launch of engine '{}' has no argument for it", pool.engine.name)),
            }
        }
        ["work", w, rest @ ..] => {
            let pools = work_pools(rd, &rendered, w);
            let unwritten = pools
                .iter()
                .filter_map(|p| rd.pool(p))
                .find_map(|p| launch::assemble(rd, p, s.record, None).work_unwritten(&rest.join(".")).map(str::to_string));
            match unwritten {
                _ if pools.is_empty() => Reading::Leave(format!("no pool {target} starts runs work '{w}'")),
                Some(why) => Reading::Leave(why),
                None => Reading::Read,
            }
        }
        ["replicas", "pools", _, "at-least"] => Reading::Read,
        ["replicas", ..] => Reading::Leave(format!("{target} starts a fixed count, `at-least`, and changes it only through a new revision")),
        ["route", "then"] => Reading::Read,
        ["route", "then", step, ..] => {
            let (from, to) = step.split_once("->").unwrap_or((step, ""));
            let a = work_pools(rd, &rendered, from);
            if !a.is_empty() && a == work_pools(rd, &rendered, to) {
                Reading::Read
            } else {
                Reading::Leave(format!("the step from '{from}' to '{to}' crosses pools, and {target} passes nothing between them"))
            }
        }
        ["route", "api" | "starts-at" | "also-starts-at", ..] => {
            let starts: Vec<String> = rd.route.starts_at.iter().chain(rd.route.also_starts_at.iter()).cloned().collect();
            let served = starts
                .iter()
                .all(|s| work_pools(rd, &rendered, s).iter().any(|p| rd.pool(p).is_some_and(|x| x.engine.ports.iter().any(|q| q.serves.iter().any(|s| s == "api")))));
            if !starts.is_empty() && served {
                Reading::Read
            } else {
                Reading::Leave(format!("the work a request starts at is not served by a pool {target} lists in its endpoints file"))
            }
        }
        ["route", "answers-from"] => {
            let answers = rd.route.answers_from.clone().or_else(|| rd.route.starts_at.clone()).unwrap_or_default();
            let start = rd.route.starts_at.clone().unwrap_or_default();
            let a = work_pools(rd, &rendered, &answers);
            if !a.is_empty() && a == work_pools(rd, &rendered, &start) {
                Reading::Read
            } else {
                Reading::Leave(format!("the work that answers runs on another pool than the one a request reaches, and {target} passes nothing between them"))
            }
        }
        // The engine process this target starts keeps its own cache in
        // place, as it does in a pod: what it holds is never older than what
        // it last wrote. Read as the container targets read it; a written
        // bound other than `none` stays a fact nothing here holds.
        ["keeps", k, "stale-at-most"]
            if f.value.as_str() == Some("none")
                && rd.keeps.iter().find(|x| x.name == *k).is_some_and(|x| x.home.as_deref().is_none_or(|h| rendered.contains(h))) =>
        {
            Reading::Read
        }
        _ => Reading::Leave(format!("nothing {target} writes holds it")),
    }
}

/// The thin pieces in the order a field is offered to them.
const PIECE_ORDER: [Piece; 5] = [Piece::Walker, Piece::Gateway, Piece::EngineAgent, Piece::Controller, Piece::Observer];

/// Account for every field this target was given: read it, have a thin
/// piece the site runs carry it, leave it unrendered (`best-effort`), or
/// refuse it (`never`). A `tuned` decision with no controller to tune it is
/// refused when the field is `never` and unrendered otherwise. `own` reads
/// what is the target's own before the shared reading.
pub(crate) fn account(s: &Slice, w: &mut Writer, own: &dyn Fn(&FieldFact) -> Option<Reading>) {
    let rd = s.resolved;
    let rows = carriers();
    let controller = s.profile.contains(&Piece::Controller);
    let runs = if s.profile.is_empty() {
        "none of `pact`'s pieces".to_string()
    } else {
        s.profile.iter().map(|p| p.word()).collect::<Vec<_>>().join(", ")
    };
    for f in rd.fields.iter().filter(|f| s.assigned.contains(&f.path)) {
        let tuned = f.decided.as_ref().and_then(|d| d.get("how")).and_then(Value::as_str) == Some("tuned");
        if tuned && !controller {
            let why = "a tuned decision, and this site runs no controller to tune it";
            if f.is_never() {
                w.refuse(
                    Refusal::new(
                        THIN_PIECE,
                        format!("'{}' is {why}", f.path),
                        "a site profile whose `runs:` holds `controller`".to_string(),
                        format!("the site runs {runs}"),
                        format!("Write '{}' as a fixed value, or render at a site whose profile runs a controller.", f.path),
                    )
                    .on(f.path.clone()),
                );
            } else {
                w.unrendered(&f.path, why);
            }
            continue;
        }
        let reading = own(f).unwrap_or_else(|| common_reading(s, f));
        let why = match reading {
            Reading::Read => {
                w.read(&f.path);
                continue;
            }
            Reading::Leave(why) => why,
        };
        if let Some(piece) = PIECE_ORDER.into_iter().find(|p| s.profile.contains(p) && piece_carries(&rows, *p, f)) {
            w.carried(&f.path, piece, &why);
        } else if f.is_never() {
            w.refuse(
                Refusal::new(
                    UNRENDERABLE,
                    format!("'{}' may never be left to a target's default, and {why}", f.path),
                    "a target that writes it, or a thin piece of `pact` that carries it".to_string(),
                    format!("the site runs {runs}, and none of them carries it"),
                    format!("Render with a target whose record carries `{}`, or run a piece that carries it.", f.path),
                )
                .on(f.path.clone()),
            );
        } else {
            w.unrendered(&f.path, &why);
        }
    }
}

/// What the headers of one unit's objects at one revision say.
#[derive(Default)]
struct HeaderUnit {
    pool: Option<String>,
    replicas: BTreeSet<String>,
    /// The lowest generation any of its objects carries: a fence rejects a
    /// lower generation, so the lowest is what a write must clear.
    generation: Option<u64>,
    drained: bool,
}

/// Whether a `pact/drained` label says yes.
fn says_yes(v: &str) -> bool {
    matches!(v, "true" | "yes")
}

/// Read the labels back from the headers of rendered text: one unit per
/// (`pact/unit`, `pact/revision`) — while a ramp runs, the jobs or services of
/// the old revision and the new are both there — its pool, how many replicas
/// carry it, the fence generation it was written under (`pact/generation`,
/// the lowest of its objects') and whether it was drained (`pact/drained`
/// on any of its objects; the label a driver writes, never a renderer).
pub(crate) fn observe_text(objects: &[Object]) -> ObservedSlice {
    let mut units: BTreeMap<(String, Option<String>), HeaderUnit> = BTreeMap::new();
    for o in objects {
        let Body::Text { text, .. } = &o.body else {
            continue;
        };
        let mut labels: BTreeMap<&str, &str> = BTreeMap::new();
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix('#') else {
                continue;
            };
            if let Some((k, v)) = rest.trim().split_once(": ")
                && k.starts_with("pact/")
            {
                labels.entry(k.trim()).or_insert(v.trim());
            }
        }
        let Some(unit) = labels.get(names::UNIT) else {
            continue;
        };
        let revision = labels.get(names::REVISION).map(|r| (*r).to_string());
        let e = units.entry(((*unit).to_string(), revision)).or_default();
        if e.pool.is_none() {
            e.pool = labels.get(names::POOL).map(|p| (*p).to_string());
        }
        e.replicas.insert(labels.get(REPLICA).copied().unwrap_or("0").to_string());
        if let Some(g) = labels.get(names::GENERATION).and_then(|g| g.parse::<u64>().ok()) {
            e.generation = Some(e.generation.map_or(g, |was| was.min(g)));
        }
        e.drained |= labels.get(names::DRAINED).is_some_and(|d| says_yes(d));
    }
    ObservedSlice {
        generation: None,
        units: units
            .into_iter()
            .map(|((unit, revision), u)| ObservedUnit {
                unit,
                revision,
                role: None,
                mode: None,
                drained: u.drained,
                replicas: i64::try_from(u.replicas.len()).ok(),
                pool: u.pool,
                generation: u.generation,
                ..Default::default()
            })
            .collect(),
        co_writers: Vec::new(),
        split_shares: Vec::new(),
        ..Default::default()
    }
}

/// What `describe()` says of a text target: every slot it needs (refused
/// when the record lacks one), every optional one the record has, its
/// objects and its one mode.
pub(crate) fn describe_text(record: &TargetRecord, required: &[&str], optional: &dyn Fn(&str) -> bool, objects: &[&str]) -> Result<Description, Vec<Refusal>> {
    let mut missing = Vec::new();
    for slot in required {
        if !record.slots.contains_key(*slot) {
            missing.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{} lists no slot '{slot}'", record.file),
                    format!("a line of the target's files to write '{slot}' with"),
                    String::new(),
                    format!("Add `{slot}:` under `slots:` in {}, with where it was read.", record.file),
                )
                .at(record.file.clone()),
            );
        }
    }
    for object in objects {
        if !record.objects.contains_key(*object) {
            missing.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{} lists no object '{object}'", record.file),
                    format!("the kind of object '{object}' is, with where it was read"),
                    String::new(),
                    format!("Add `{object}:` under `objects:` in {}.", record.file),
                )
                .at(record.file.clone()),
            );
        }
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    let mut slots: Vec<String> = required.iter().map(|s| (*s).to_string()).collect();
    slots.extend(record.slots.keys().filter(|k| optional(k)).cloned());
    slots.sort();
    slots.dedup();
    Ok(Description {
        slots,
        objects: objects.iter().map(|o| (*o).to_string()).collect(),
        modes: vec![Mode::Native],
        co_writers: Vec::new(),
    })
}

// ---------------------------------------------------------------------------
// The bare-metal renderer.

/// The renderer `bare-metal` records name.
pub struct BareMetal;

const REQUIRED: [&str; 19] = [
    "label",
    "unit-section",
    "description",
    "binds-to",
    "after",
    "service-section",
    "environment-file",
    "exec-start",
    "run-image",
    "run-program",
    "run-environment",
    "run-file",
    "environment-line",
    "unit-name",
    "environment-name",
    "endpoint-name",
    "endpoint-address",
    "endpoint-port",
    "endpoint-label",
];

/// Spelled where the record has them: CPU affinity, device selection, the
/// restart budget, and a watchdog from the engine's `alive` probe.
const OPTIONAL: [&str; 10] = [
    "watchdog-port-probe",
    "cpu-affinity",
    "numa-policy",
    "numa-mask",
    "device-selection",
    "restart",
    "restart-at-most",
    "restart-within",
    "watchdog",
    "watchdog-probe",
];

/// The units a length of time may be written in for the service manager to
/// read it as `pact` does: a strict subset both readers share. A length
/// written any other way is left unrendered, never guessed at.
const SPAN_UNITS: [&str; 5] = ["ms", "s", "m", "h", "d"];

/// `text` as the service manager's time span, when it is a run of
/// `<digits><unit>` parts in [`SPAN_UNITS`] (`10m`, `1m30s`).
fn time_span(text: &str) -> Option<String> {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut rest = t.as_str();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        if digits == 0 {
            return None;
        }
        let after = &rest[digits..];
        let unit_len = after.find(|c: char| c.is_ascii_digit()).unwrap_or(after.len());
        if !SPAN_UNITS.contains(&&after[..unit_len]) {
            return None;
        }
        rest = &after[unit_len..];
    }
    Some(t)
}

/// How often a unit may be restarted in place, and within how long.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RestartBudget {
    at_most: u64,
    within: String,
}

fn field_text(rd: &ResolvedDeployment, path: &str) -> Option<String> {
    rd.field(path).and_then(|f| match &f.value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// The restart budget of `pool`'s units: the pool's `restarts:` when it
/// writes one, else the record's `restart-at-most` and `restart-within`
/// limits (the service manager's own defaults, written out so a unit says
/// what it is held to). `None` — no restart in place, a failed unit is
/// replaced — when the budget is zero, when the record spells no restart, or
/// when the window cannot be written as a time span (then the field is left
/// unrendered by [`restart_reading`]).
fn restart_budget(rd: &ResolvedDeployment, record: &TargetRecord, pool: &PoolNode) -> Option<RestartBudget> {
    if !record.slots.contains_key("restart") {
        return None;
    }
    let written = field_text(rd, &format!("pools.{}.restarts.at-most", pool.name));
    let (at_most, within) = match written {
        Some(n) => (n, field_text(rd, &format!("pools.{}.restarts.within", pool.name))?),
        None => (record.limit("restart-at-most")?.value.clone()?, record.limit("restart-within")?.value.clone()?),
    };
    let at_most: u64 = at_most.trim().parse().ok()?;
    if at_most == 0 {
        return None;
    }
    Some(RestartBudget {
        at_most,
        within: time_span(&within)?,
    })
}

/// How this target reads `pools.<p>.restarts.*`: written as the unit's
/// restart lines, or left with why.
fn restart_reading(rd: &ResolvedDeployment, record: &TargetRecord, pool: &str) -> Reading {
    if !record.slots.contains_key("restart") {
        return Reading::Leave(format!("{} spells no restart of a failed unit", record.file));
    }
    let within = field_text(rd, &format!("pools.{pool}.restarts.within")).unwrap_or_default();
    if time_span(&within).is_none() {
        return Reading::Leave(format!(
            "the window '{within}' is not written in whole {} only, the parts the service manager reads as pact does",
            SPAN_UNITS.join(", ")
        ));
    }
    Reading::Read
}

/// `text` inside a quoted word of a unit's command line: `%` and `$` doubled
/// (the service manager's own specifiers), `\` and `"` escaped.
fn inside_quotes(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$")
}

/// The watchdog of `pool`'s units: the container runner's health check,
/// asking the engine's `alive` probe on the machine itself, every
/// `watchdog-every`, and killing a unit that does not answer so the service
/// manager restarts it within its budget. `None` where the engine spells no
/// `alive` probe or the record no watchdog, and on a machine that `answers`
/// no calls: a unit served from its leader has nothing listening on the
/// others, and a check there would kill them for ever.
fn watchdog(w: &mut Writer, record: &TargetRecord, pool: &PoolNode, answers: bool) -> Option<String> {
    if !answers || !w.has_slot("watchdog") {
        return None;
    }
    let probe = pool.engine.probes.iter().find(|p| p.name == "alive")?;
    let port = pool.engine.ports.iter().find(|p| p.name == probe.port)?;
    let every = record.limit("watchdog-every").and_then(|l| l.value.clone())?;
    // A probe with no address asks whether the port is open; what a port
    // answers beyond that (gRPC's health call) nothing on the machine asks.
    let ask = if probe.path.is_empty() {
        w.has_slot("watchdog-port-probe").then(|| w.line("watchdog-port-probe", &[], &port.number.to_string()))??
    } else {
        w.line("watchdog-probe", &[&port.number.to_string()], &probe.path)?
    };
    w.line("watchdog", &[&inside_quotes(&ask)], &every)
}

const OBJECTS: [&str; 4] = ["service-unit", "environment", "settings-file", "endpoints"];

/// A word of a unit's command line: a supplied variable as it stands (the
/// service manager expands it), anything else with its `$` and `%` doubled
/// and quoted when it holds a space or a quote.
fn unit_word(arg: &str, supplied: &[&str]) -> String {
    if supplied.contains(&arg) {
        return arg.to_string();
    }
    let escaped = arg.replace('%', "%%").replace('$', "$$");
    if !escaped.is_empty() && !escaped.chars().any(|c| c.is_whitespace() || "\"'\\;".contains(c)) {
        return escaped;
    }
    format!("\"{}\"", escaped.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A value of an environment file: as it stands when plain, else quoted.
fn env_value(v: &str) -> String {
    if !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:,@+=".contains(c)) {
        return v.to_string();
    }
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The name a process reads a supplied variable by: `${NAME}` or `$NAME`.
fn variable_name(reads_as: &str) -> &str {
    let t = reads_as.trim();
    t.strip_prefix("${")
        .and_then(|x| x.strip_suffix('}'))
        .or_else(|| t.strip_prefix('$'))
        .unwrap_or(t)
}

/// `a-b` (or `a`) for an inclusive range.
fn span(first: u64, last: u64) -> String {
    if first == last { first.to_string() } else { format!("{first}-{last}") }
}

/// The cores (and NUMA nodes) of the devices a process holds, as a share of
/// the machine's: `None` where the class says no cores.
fn affinity(rd: &ResolvedDeployment, at: &Placed) -> Option<(String, Option<String>)> {
    let class = rd.cluster.classes.iter().find(|c| c.name == at.class)?;
    let cores = whole(class.cores?);
    if cores == 0 {
        return None;
    }
    let per_device = cores.checked_div(at.machine_devices).unwrap_or(0);
    let (first, last) = if per_device == 0 {
        (0, cores - 1)
    } else {
        (at.first_device * per_device, ((at.first_device + at.devices) * per_device).min(cores) - 1)
    };
    let numa = class.numa_nodes.map(whole).filter(|n| *n > 0).map(|n| {
        let per_node = (cores / n).max(1);
        span((first / per_node).min(n - 1), (last / per_node).min(n - 1))
    });
    Some((span(first, last), numa))
}

/// The devices a process was placed on, selected for it on its machine: a
/// line through the record's `device-selection` slot, keyed by the name the
/// device class gives this target for selecting them (`requested-as.<this
/// target>`), its value the devices' places on the machine. A processor
/// class selects nothing; a device class that gives no such name is refused,
/// since two processes on one machine would otherwise both start on its
/// first devices. The variable written, when one was.
fn select_devices(s: &Slice, w: &mut Writer, out: &mut String, pool: &PoolNode, at: &Placed) -> Option<String> {
    let rd = s.resolved;
    let class = rd.cluster.classes.iter().find(|c| c.name == at.class)?;
    if class.kind.as_deref() == Some("cpu") {
        return None;
    }
    match class.requested_as.get(s.target) {
        Some(var) => {
            let list: Vec<String> = (at.first_device..at.first_device + at.devices).map(|d| d.to_string()).collect();
            put(w, out, "device-selection", &[var], &list.join(","));
            Some(var.clone())
        }
        None => {
            w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!(
                        "device class '{}' of cluster '{}' gives no name '{}' selects its devices by, and a process of pool '{}' must start on the devices it was placed on",
                        class.name, rd.cluster.name, s.target, pool.name
                    ),
                    format!("`requested-as: {{{}: <the variable that selects the devices>}}` on the class", s.target),
                    format!(
                        "it gives names for {}",
                        if class.requested_as.is_empty() { "no system".to_string() } else { class.requested_as.keys().cloned().collect::<Vec<_>>().join(", ") }
                    ),
                    format!("Add a `{}:` line to `requested-as:` of device class '{}' in clusters/{}/cluster.yaml.", s.target, class.name, rd.cluster.name),
                )
                .on(format!("pools.{}.runs-on.devices", pool.name)),
            );
            None
        }
    }
}

/// Everything the units of one replica need to name each other.
struct Replica<'a> {
    pool: &'a PoolNode,
    group: Group,
    replica: u64,
    parts: Vec<Part>,
}

impl Replica<'_> {
    fn ranks(&self) -> u64 {
        self.parts.iter().map(pods).sum()
    }

    /// The instance name of `rank` of part `i`.
    fn name(&self, record: &TargetRecord, d: &str, i: usize, rank: u64) -> String {
        let shown = (self.ranks() > 1).then_some(rank);
        instance_name(record, d, &self.pool.name, &self.group, self.replica, self.parts[i].member.as_deref(), shown)
    }
}

impl BareMetal {
    #[allow(clippy::too_many_arguments)]
    fn instance(&self, s: &Slice, lock: &Lock, w: &mut Writer, r: &Replica, i: usize, rank: u64, a: &Assembled, placed: Option<&[Placed]>) {
        let rd = s.resolved;
        let record = s.record;
        let d = &rd.deployment;
        let part = &r.parts[i];
        let pool = r.pool;
        let name = r.name(record, d, i, rank);
        let at = placed.and_then(|p| placed_at(p, &pool.name, &r.group.class, r.replica, part.member.as_deref(), rank));
        let leader = placed.and_then(|p| placed_at(p, &pool.name, &r.group.class, r.replica, part.member.as_deref(), 0));
        let folder = at.map(|p| format!("{}/", p.machine)).unwrap_or_default();
        let is_leader = rank == 0;
        let used = supplied_used(record, a, is_leader);
        let supplied: Vec<&str> = used.iter().map(|(_, v)| *v).collect();

        // The environment file: the engine's variables, then the launch
        // variables this instance is given, by the names the record reads
        // them as.
        let mut env: BTreeMap<String, String> = a.env.clone();
        for (var, reads_as) in &used {
            let value = match *var {
                "rank" | "node-rank" => Some(rank.to_string()),
                "local-rank" => Some("0".to_string()),
                // One process per machine: the first data-parallel rank this
                // machine holds is its place among the member's machines times
                // the ranks one machine holds, worked out here, never on the
                // machine.
                "dp-start-rank" => launch::statics(&part.pool).get("dp-local").and_then(|n| n.parse::<u64>().ok()).map(|n| (rank * n).to_string()),
                "leader-address" => leader.and_then(|l| l.address.clone()),
                "own-address" => at.and_then(|l| l.address.clone()),
                "leader-port" => match record.limit("leader-port").and_then(|l| l.value.clone()) {
                    Some(v) => Some(v),
                    None => {
                        w.refuse(
                            Refusal::new(
                                CANNOT_CARRY,
                                format!("{} supplies 'leader-port' and says no port for it", record.file),
                                "`limits.leader-port.value`, the port a member's first machine listens on for the others".to_string(),
                                String::new(),
                                format!("Add `leader-port: {{value: ..., read-from: ...}}` under `limits:` in {}.", record.file),
                            )
                            .at(record.file.clone()),
                        );
                        None
                    }
                },
                other => {
                    w.refuse(
                        Refusal::new(
                            NOT_SUPPLIED,
                            format!("{} supplies the launch variable '{other}', and {} has no value for it on a machine", record.file, s.target),
                            format!("a value of '{other}' for each process"),
                            "values are known for rank, node-rank, local-rank, dp-start-rank, own-address, leader-address and leader-port".to_string(),
                            format!("Render pool '{}' on a target that supplies '{other}'.", pool.name),
                        )
                        .on(format!("pools.{}.engine", pool.name)),
                    );
                    None
                }
            };
            if let Some(v) = value {
                // The service manager fills no variable in inside this file,
                // so an engine's own variable that asks for this one is
                // given the value itself.
                env.values_mut().filter(|held| *held == reads_as).for_each(|held| held.clone_from(&v));
                env.insert(variable_name(reads_as).to_string(), v);
            }
        }
        let mut extra: Vec<(&str, String)> = vec![(REPLICA, r.replica.to_string())];
        if let Some(m) = &part.member {
            extra.push((MEMBER, m.clone()));
        }
        extra.push((RANK, rank.to_string()));
        let mut env_text = String::new();
        header(w, &mut env_text, rd, lock, pool, &extra);
        for (k, v) in &env {
            put(w, &mut env_text, "environment-line", &[k], &env_value(v));
        }
        // Every variable of the file, for the container: it is given each by
        // name and takes the value the service manager read. The container
        // runner reads a file of its own another way, quotes and all.
        let mut given: BTreeSet<String> = env.keys().cloned().collect();
        if let Some(at) = at {
            given.extend(select_devices(s, w, &mut env_text, pool, at));
        }
        let env_name = w.line("environment-name", &[&name], "").unwrap_or_else(|| format!("{name}.env"));
        let env_path = match record.limit("environment-folder").and_then(|l| l.value.clone()) {
            Some(f) => format!("{}/{env_name}", f.trim_end_matches('/')),
            None => env_name.clone(),
        };
        if let Some(id) = emit(w, "environment", &name, &format!("{folder}{env_name}"), "text/plain", env_text) {
            w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        }

        // The files the engine reads its settings from, installed beside the
        // environment file and given to the container at their own paths.
        let installed = record.limit("environment-folder").and_then(|l| l.value.clone()).unwrap_or_default();
        let mut options: Vec<String> = given.iter().filter_map(|k| w.line("run-environment", &[k], "")).collect();
        for (key, path, text) in launch_files(w, pool, a) {
            let kept = format!("{name}-{key}");
            let source = format!("{}/{kept}", installed.trim_end_matches('/'));
            options.extend(w.line("run-file", &[&path], &source));
            if let Some(id) = emit(w, "settings-file", &kept, &format!("{folder}{kept}"), "text/plain", text) {
                w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
            }
        }

        // The unit file.
        let mut unit = String::new();
        header(w, &mut unit, rd, lock, pool, &extra);
        put(w, &mut unit, "unit-section", &[], "");
        put(w, &mut unit, "description", &[], &format!("pool {} of deployment {d}, machine rank {rank} of replica {}", pool.name, r.replica));
        let unit_name = |w: &mut Writer, n: &str| w.line("unit-name", &[n], "").unwrap_or_else(|| n.to_string());
        for (j, other) in r.parts.iter().enumerate() {
            for k in 0..pods(other) {
                if j == i && k == rank {
                    continue;
                }
                let n = r.name(record, d, j, k);
                let n = unit_name(w, &n);
                put(w, &mut unit, "binds-to", &[], &n);
            }
        }
        let order = pool.engine.launch.as_ref().map(|l| l.start_order.as_str()).unwrap_or("together");
        match (order, is_leader) {
            ("leader-first", false) => {
                let n = unit_name(w, &r.name(record, d, i, 0));
                put(w, &mut unit, "after", &[], &n);
            }
            ("workers-first", true) => {
                for k in 1..pods(part) {
                    let n = unit_name(w, &r.name(record, d, i, k));
                    put(w, &mut unit, "after", &[], &n);
                }
            }
            _ => {}
        }
        // Supervision: restarted in place on failure, at most the pool's
        // budget within its window; past it the service manager stops
        // restarting it and the unit is replaced (docs/102 §6.7, §6.9).
        let budget = restart_budget(rd, record, pool);
        if let Some(b) = &budget {
            put(w, &mut unit, "restart-at-most", &[], &b.at_most.to_string());
            put(w, &mut unit, "restart-within", &[], &b.within);
        }
        put(w, &mut unit, "service-section", &[], "");
        put(w, &mut unit, "environment-file", &[], &env_path);
        // Every rank, or the first machine of the first member: the same
        // processes the endpoints file lists.
        let answers = serves_from_every_rank(pool) || (i == 0 && is_leader);
        let watch = watchdog(w, record, pool, answers);
        // The program the engine's build starts, in place of whatever the
        // image starts by itself: its first word an option of the runner, the
        // rest before the launch's arguments.
        let program = pool.engine.image.as_ref().map(|i| i.command.as_slice()).unwrap_or_default();
        let starts = program.first().and_then(|p| w.line("run-program", &[&unit_word(p, &[])], ""));
        let image = image(w, pool).map(|i| watch.into_iter().chain(starts).chain([i]).collect::<Vec<_>>().join(" "));
        let passed = options.join(" ");
        if let Some(image) = image
            && let Some(runner) = w.line("run-image", &[&passed, &image], "")
        {
            let args = if is_leader { &a.leader } else { &a.workers };
            let mut command = runner;
            for word in program.iter().skip(1) {
                command.push(' ');
                command.push_str(&unit_word(word, &[]));
            }
            for arg in args {
                command.push(' ');
                command.push_str(&unit_word(arg, &supplied));
            }
            put(w, &mut unit, "exec-start", &[], &command);
        }
        if let Some(at) = at
            && w.has_slot("cpu-affinity")
            && let Some((cores, numa)) = affinity(rd, at)
        {
            put(w, &mut unit, "cpu-affinity", &[], &cores);
            if let Some(nodes) = numa
                && w.has_slot("numa-mask")
            {
                put(w, &mut unit, "numa-policy", &[], "");
                put(w, &mut unit, "numa-mask", &[], &nodes);
            }
        }
        if budget.is_some() {
            put(w, &mut unit, "restart", &[], "");
        }
        let file_name = unit_name(w, &name);
        if let Some(id) = emit(w, "service-unit", &name, &format!("{folder}{file_name}"), "text/plain", unit) {
            w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        }
    }
}

impl Renderer for BareMetal {
    fn id(&self) -> &'static str {
        "bare-metal"
    }

    fn version(&self) -> u32 {
        2
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        describe_text(record, &REQUIRED, &|k| OPTIONAL.contains(&k), &OBJECTS)
    }

    fn render(&self, s: &Slice, lock: &Lock, _mode: Mode, w: &mut Writer) {
        let rd = s.resolved;
        arithmetic_in_record(w, s.record);
        let pools: Vec<&PoolNode> = rd.pools.iter().filter(|p| s.starts(p)).collect();
        let placed = match place(rd, &pools, "every process is a service of one of them") {
            Ok(p) => Some(p),
            Err(r) => {
                w.refuse(*r);
                None
            }
        };
        // With nowhere to place them the render is refused already: one
        // replica of each group is written, for what its launch says, and not
        // the thousands a count may ask for.
        for pool in &pools {
            for group in groups(rd, pool) {
                let written = if placed.is_some() { group.replicas } else { group.replicas.min(1) };
                for replica in 0..written {
                    let r = Replica {
                        pool,
                        group: group.clone(),
                        replica,
                        parts: parts(pool),
                    };
                    for i in 0..r.parts.len() {
                        let a = launch::assemble(rd, &r.parts[i].pool, s.record, None);
                        for refusal in &a.refusals {
                            w.refuse(refusal.clone());
                        }
                        for rank in 0..pods(&r.parts[i]) {
                            self.instance(s, lock, w, &r, i, rank, &a, placed.as_deref());
                        }
                    }
                }
            }
        }
        if let Some(placed) = &placed {
            let list = endpoints(s.record, rd, &pools, placed);
            write_endpoints(w, rd, lock, &list);
        }
        let record = s.record;
        account(s, w, &|f| {
            let segs: Vec<&str> = f.path.split('.').collect();
            match segs.as_slice() {
                ["pools", _, "runs-on", "keep-together", ..] => Some(Reading::Leave(
                    "machines are filled first-fit in name order, and the placement knows no level above the machine".to_string(),
                )),
                ["pools", p, "restarts", ..] => Some(restart_reading(rd, record, p)),
                _ => None,
            }
        });
    }

    fn observe(&self, objects: &[Object], _record: &TargetRecord) -> ObservedSlice {
        observe_text(objects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_word_is_quoted_only_where_it_must_be() {
        assert_eq!(unit_word("serve", &[]), "serve");
        assert_eq!(unit_word("${PACT_NODE_RANK}", &["${PACT_NODE_RANK}"]), "${PACT_NODE_RANK}");
        assert_eq!(unit_word("$HOME", &[]), "$$HOME");
        assert_eq!(unit_word("50%", &[]), "50%%");
        assert_eq!(unit_word("a b", &[]), "\"a b\"");
        assert_eq!(unit_word(r#"{"k":"v"}"#, &[]), r#""{\"k\":\"v\"}""#);
    }

    #[test]
    fn a_supplied_variable_is_read_by_its_name() {
        assert_eq!(variable_name("${PACT_RANK}"), "PACT_RANK");
        assert_eq!(variable_name("$SOME_RANK"), "SOME_RANK");
    }

    #[test]
    fn a_range_is_one_number_or_two() {
        assert_eq!(span(3, 3), "3");
        assert_eq!(span(0, 31), "0-31");
    }
}
