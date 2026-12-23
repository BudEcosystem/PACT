//! **The revision lock** (docs/102 §8.6, plan §4).
//!
//! A revision is `(deployment digest, lock digest)`. The lock names, by
//! digest, every file of the catalogue the deployment was checked against —
//! its cluster, the engines and plugins its pools run, the records it names,
//! the packages it uses, the model rows it loads, every render-target and
//! substrate record, and the specification compiled into `pact` — and the
//! compiler that reads it. A record edit therefore never changes a running
//! revision: it makes the lock stale, and a stale lock is refused until
//! `pact check --lock` makes a new revision.
//!
//! Everything here is pure: what a deployment depends on, the digests, and
//! which inputs moved. Writing `lock.yaml` is the command line's. The lock is
//! read back from `deployments/<d>/lock.yaml`, which the loader reads as the
//! deployment's `lock:` field, the way `probed.yaml` is read beside a
//! cluster.
//!
//! Digests are of the canonical document (`pact_doc::digest`): reordering
//! keys, reflowing a line or adding a comment moves nothing.
//!
//! **What a revision reads** ([`inputs`]), each keyed by where it is in the
//! catalogue and nothing else, so the lock never depends on the folder it was
//! written from:
//!
//! | Input | Key | Read because |
//! |---|---|---|
//! | the cluster record, with its probed facts | `clusters/<c>` | the deployment's `cluster:` |
//! | the site profile | `records/profiles/<p>` | that cluster's `profile:` |
//! | each pool's engine | `engines/<e>` | `pools.<p>.engine` |
//! | each plugin installed into it | `records/engine-plugins/<x>` | installed under the pool's capability key |
//! | each model row | `catalog.yaml#models/<m>` | `pools.<p>.models`, `work.<w>.model`; an alias is its row's name |
//! | each artefact | `records/artefacts/<a>` | a pool setting whose value names one |
//! | each package | `packages/<p>/<v>` | `uses:` (its digest leaves its fixtures out) |
//! | each scorer | `records/scorers/<s>` | `route.chooses-by[].scorer` |
//! | each store | `records/stores/<s>` | `keeps.<k>.tiers.<t>.store` |
//! | each transport | `records/transports/<t>` | `hand-offs.<h>.over` |
//! | each render target it covers ([`covers`]), and the substrate each names | `records/render-targets/<t>`, `records/substrates/<s>` | what a render on those targets reads |
//! | on a site whose profile says `egress: none` | `records/artefacts/<root>` of each `signature-roots:` entry, `bindings/<b>` of every workspace bound to the deployment (directly or through a fallback) and `records/artefacts/<judge>` of each of its judges | what its air-gap bundle holds |
//! | the specification compiled into `pact` | `spec/schema.yaml`, `spec/serving-fit.yaml`, `spec/hardware-fit.yaml`, `spec/serving-change.yaml`, `spec/serving-gate.yaml` | what the checks, the fit, the diff, the planner and the gate read |
//!
//! **What a revision needs** ([`needs`], docs/102 §8.7 rule 14): the versions
//! the pieces of `pact` that run beside the engines must read to carry it —
//! `schema` (the format version, [`pact_doc::SPEC_VERSION`]), `walker-ir`
//! ([`RESOLVED_VERSION`]) and `reconciler` ([`RECONCILER_VERSION`]). Written
//! as the lock's `needs:`, in its digest, and held against the running control
//! plane by the diff: [`unmet`] names each piece missing or older than the
//! revision needs ([`version_meets`]), and [`inputs_moved`] names the inputs
//! two locks disagree on (the platform's among them are a P-class change).
//!
//! **Which render targets** ([`covers`]). A deployment does not say where it is
//! rendered, so its lock does: the targets `pact check --lock --target <t>`
//! named, kept when it is locked again, or every one the catalogue has when
//! none was named. The record of a target outside them moves nothing here, and
//! a render on one is refused by the command line until the lock covers it.
//!
//! Everything is read from the MERGED deployment, so what a package brings
//! (its scorers, its stores) is read as well as what the deployment writes.
//! A file of the catalogue outside this set can change, and the lock stays
//! fresh.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-stale-lock` | at the lock file, once for each input whose digest moved, that the revision now reads and the lock does not name, or that is gone; and for a `lock-version` this `pact` does not write (the deployment's own text and the compiler are held by the command line, which knows them) |
//! | `serving/a-lock-written-by-hand` | `lock:` written anywhere but `deployments/<d>/lock.yaml` (inside `deployment.yaml`, or by a package); a lock whose `digest:` is not the digest of what it holds |

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::capability::{Key, installed};
use super::resolved::{RESOLVED_VERSION, json};
use super::{Catalogue, Merged, at, span_of, text_of, words};

/// The shape of lock this module writes and reads.
pub const LOCK_VERSION: i64 = 1;

/// The rule a lock that no longer matches what it names is refused under.
pub const STALE: &str = "serving/a-stale-lock";

/// The rule a lock that `pact check --lock` did not write is refused under.
pub const BY_HAND: &str = "serving/a-lock-written-by-hand";

/// The file beside `deployment.yaml` that holds a deployment's lock, and the
/// only place one is read from.
pub const FILE: &str = "lock.yaml";

/// The comment every `lock.yaml` starts with.
pub const HEADER: &str = "# Written by `pact check --lock`. Never by hand: a lock that does not match\n\
                          # what it names is refused.\n";

/// The specification compiled into `pact`, which every revision is checked
/// against.
pub const SPEC_SCHEMA: &str = include_str!("../../../../spec/schema.yaml");
pub const SPEC_SERVING_FIT: &str = include_str!("../../../../spec/serving-fit.yaml");
pub const SPEC_HARDWARE_FIT: &str = include_str!("../../../../spec/hardware-fit.yaml");
/// Live change as data (docs/102 §8): classes, topology, drift families,
/// writers and fencing.
pub const SPEC_SERVING_CHANGE: &str = include_str!("../../../../spec/serving-change.yaml");
/// The eval gate as data (docs/102 §6.11): triggers and the minimum cases.
pub const SPEC_SERVING_GATE: &str = include_str!("../../../../spec/serving-gate.yaml");

/// The version of the planner's reading of a revision (the diff, the change
/// classes, the op DAG). `pact-control` states the same constant, and a test
/// holds the two equal.
pub const RECONCILER_VERSION: u32 = 1;

/// `spec/serving-change.yaml` as compiled into `pact`, read.
pub fn serving_change() -> Option<Node> {
    pact_doc::parse_yaml(SPEC_SERVING_CHANGE, camino::Utf8Path::new("spec/serving-change.yaml")).ok()
}

/// `spec/serving-gate.yaml` as compiled into `pact`, read.
pub fn serving_gate() -> Option<Node> {
    pact_doc::parse_yaml(SPEC_SERVING_GATE, camino::Utf8Path::new("spec/serving-gate.yaml")).ok()
}

/// What every revision this `pact` locks needs of the pieces that carry it:
/// `schema`, `walker-ir` and `reconciler`, each the version this build reads.
pub fn needs() -> BTreeMap<String, String> {
    [
        ("reconciler".to_string(), RECONCILER_VERSION.to_string()),
        ("schema".to_string(), pact_doc::SPEC_VERSION.to_string()),
        ("walker-ir".to_string(), RESOLVED_VERSION.to_string()),
    ]
    .into_iter()
    .collect()
}

/// One thing a revision needs that a running control plane does not give
/// (docs/102 §8.7 rule 13): the piece, the version the revision needs, and
/// the version running (`None`: the piece did not say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmet {
    pub piece: String,
    pub needs: String,
    pub has: Option<String>,
}

/// A version as its trailing number, with what comes before it:
/// `pact.dev/v1` is (`pact.dev/v`, 1), `2` is (``, 2).
fn version_parts(v: &str) -> (&str, Option<u64>) {
    let v = v.trim();
    let digits = v.len() - v.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (head, tail) = v.split_at(v.len() - digits);
    (head, tail.parse().ok())
}

/// Whether version `has` is at least `needs`: the same words before the
/// trailing number and a number no lower; a version that reads otherwise
/// meets a need only by being the same text.
pub fn version_meets(has: &str, needs: &str) -> bool {
    match (version_parts(has), version_parts(needs)) {
        ((h, Some(a)), (n, Some(b))) if h == n => a >= b,
        _ => has.trim() == needs.trim(),
    }
}

/// What of `needs` (a lock's `needs:`) the running pieces `has` (piece →
/// version) leave unmet, in piece order: a piece that is missing, or older
/// than the revision needs. The read side of [`needs`]: the diff refuses a
/// revision whose needs are unmet rather than half-carry it.
pub fn unmet(needs: &BTreeMap<String, String>, has: &BTreeMap<String, String>) -> Vec<Unmet> {
    needs
        .iter()
        .filter(|(piece, need)| !has.get(*piece).is_some_and(|h| version_meets(h, need)))
        .map(|(piece, need)| Unmet {
            piece: piece.clone(),
            needs: need.clone(),
            has: has.get(piece).cloned(),
        })
        .collect()
}

/// The input keys whose digest differs between two locks' `inputs` (moved,
/// added or gone), in key order, kept to the keys `keep` holds. The diff
/// reads it with the platform's inputs (`spec/serving-change.yaml`
/// `platform-inputs`) to find a P-class change under a running revision.
pub fn inputs_moved(was: &BTreeMap<String, String>, now: &BTreeMap<String, String>, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let keys: std::collections::BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    keys.into_iter().filter(|k| keep(k) && was.get(*k) != now.get(*k)).cloned().collect()
}

/// `spec/serving-fit.yaml` as compiled into `pact`, read: the tables the
/// render harness reads (`carriers:`, `launch-variables:`, `references:`).
pub fn serving_fit() -> Option<Node> {
    pact_doc::parse_yaml(SPEC_SERVING_FIT, camino::Utf8Path::new("spec/serving-fit.yaml")).ok()
}

/// Which compiler and renderers read a revision: the render crate's version
/// and a digest over it, the resolved deployment's version and each built-in
/// renderer's id and version (`pact_render::compiler_id`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompilerId {
    pub version: String,
    pub digest: String,
}

/// One deployment's revision lock.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lock {
    pub lock_version: i64,
    /// `sha256:` of the deployment as written, before packages are merged,
    /// with no `lock:` in it.
    pub deployment: String,
    /// Catalogue path → `sha256:`, sorted.
    pub inputs: BTreeMap<String, String>,
    pub compiler: CompilerId,
    /// What the pieces that carry the revision must read ([`needs`]):
    /// `schema`, `walker-ir`, `reconciler`, sorted.
    pub needs: BTreeMap<String, String>,
    /// `sha256:` over everything above.
    pub digest: String,
}

impl Lock {
    /// The first twelve hex digits of the lock's digest: what a target's
    /// revision label carries.
    pub fn short(&self) -> String {
        self.digest
            .strip_prefix("sha256:")
            .unwrap_or(&self.digest)
            .chars()
            .take(12)
            .collect()
    }
}

/// `sha256:` of what a deployment runs: the deployment with its keyed lists
/// in key order ([`super::resolve::keyed_lists_in_order`]), and without what
/// starts nothing — its `lock:`, its `description:` and the load it `expects:`
/// (`spec/serving-change.yaml` `not-diffed:`). A revision is written on every
/// pod, so a digest these moved would restart them all for a reworded
/// sentence. The load is checked against each time it is read, locked or not.
pub fn deployment_digest(schema: &pact_schema::Schema, written: &Node) -> String {
    let mut bare = super::resolve::keyed_lists_in_order(schema, written);
    if let Some(map) = bare.as_map_mut() {
        for said in ["lock", "description", "expects"] {
            map.shift_remove(said);
        }
    }
    pact_doc::digest(&bare)
}

/// `sha256:` of a record a revision reads, without its `description:`, for
/// the same reason.
fn record_digest(record: &Node) -> String {
    let mut bare = record.clone();
    if let Some(map) = bare.as_map_mut() {
        map.shift_remove("description");
    }
    pact_doc::digest(&bare)
}

fn text_digest(text: &str, name: &str) -> String {
    match pact_doc::parse_yaml(text, camino::Utf8Path::new(name)) {
        Ok(doc) => pact_doc::digest(&doc),
        Err(_) => format!("sha256:{}", super::resolved::ids::hex(text.as_bytes())),
    }
}

/// Where a render target's record is among a lock's inputs.
const TARGETS: &str = "records/render-targets/";

/// The render targets a lock covers, by name.
pub fn covered(lock: &Lock) -> BTreeSet<String> {
    lock.inputs.keys().filter_map(|k| k.strip_prefix(TARGETS)).map(str::to_string).collect()
}

/// The render targets a revision of `merged` covers: those its lock names,
/// or every one of the catalogue when it has no lock or its lock names none.
pub fn covers(cat: &Catalogue, merged: &Merged) -> BTreeSet<String> {
    let named = read(&merged.node).map(|l| covered(&l)).unwrap_or_default();
    if named.is_empty() {
        cat.subject("render-targets").into_iter().flatten().map(|(name, _)| name.clone()).collect()
    } else {
        named
    }
}

/// Every file of the catalogue the revision of `merged` reads, by catalogue
/// path, each with its digest (plan §4.1), for the render targets it
/// [`covers`]. A file outside this set can change and the lock stays fresh.
pub fn inputs(cat: &Catalogue, merged: &Merged) -> BTreeMap<String, String> {
    inputs_on(cat, merged, &covers(cat, merged))
}

/// [`inputs`], for the render targets `targets`.
fn inputs_on(cat: &Catalogue, merged: &Merged, targets: &BTreeSet<String>) -> BTreeMap<String, String> {
    let d = &merged.node;
    let mut out = BTreeMap::new();
    let add_record = |out: &mut BTreeMap<String, String>, subject: &str, name: &str| {
        if let Some(record) = cat.records(subject, name) {
            out.insert(format!("records/{subject}/{name}"), record_digest(record));
        }
    };

    // The cluster, with what the probe found; its site profile.
    if let Some(name) = d.get("cluster").and_then(text_of)
        && let Some(cluster) = cat.cluster(&name)
    {
        out.insert(format!("clusters/{name}"), record_digest(cluster));
        if let Some(profile) = cluster.get("profile").and_then(text_of) {
            add_record(&mut out, "profiles", &profile);
            // A site with no way out runs what its bundle holds, and its
            // bundle holds what the lock pinned: the roots its signatures are
            // checked against, and the eval set and judges of every workspace
            // bound to the deployment (the gate's bound set).
            if let Some(p) = cat.records("profiles", &profile)
                && p.get("egress").and_then(text_of).as_deref() == Some("none")
            {
                for root in words(p.get("signature-roots")) {
                    add_record(&mut out, "artefacts", &root);
                }
                for b in super::bindings::bound(cat, &merged.name) {
                    if let Some(entry) = cat.bindings().and_then(|all| all.get(b.record.name.as_str())) {
                        out.insert(format!("bindings/{}", b.record.name), record_digest(&entry.node));
                    }
                    for judge in &b.record.judges {
                        add_record(&mut out, "artefacts", judge);
                    }
                }
            }
        }
    }

    // Each pool's engine, the plugins installed into it under its key, the
    // model rows it loads and the artefacts its settings name.
    let mut models: Vec<String> = Vec::new();
    for (_, entry) in d.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let p = &entry.node;
        if let Some(engine) = p.get("engine").and_then(text_of)
            && let Some(record) = cat.engine(&engine)
        {
            out.insert(format!("engines/{engine}"), record_digest(record));
            for (plugin, node) in installed(cat, &Key::of_pool(p)) {
                out.insert(format!("records/engine-plugins/{plugin}"), record_digest(node));
            }
        }
        models.extend(words(p.get("models")));
        for (_, setting) in p.get("settings").and_then(Node::as_map).into_iter().flatten() {
            for value in words(Some(&setting.node)) {
                add_record(&mut out, "artefacts", &value);
            }
        }
    }
    for (_, entry) in d.get("work").and_then(Node::as_map).into_iter().flatten() {
        models.extend(entry.node.get("model").and_then(text_of));
    }
    for model in models {
        if let Some((name, row)) = model_row(cat, &model) {
            out.insert(format!("catalog.yaml#models/{name}"), record_digest(row));
        }
    }

    // The packages it uses, as they are pinned.
    for line in d.get("uses").and_then(Node::as_list).into_iter().flatten() {
        let (Some(name), Some(version)) = (
            line.get("package").and_then(text_of),
            line.get("version").and_then(text_of),
        ) else {
            continue;
        };
        if let Some(package) = cat.packages(&name, &version) {
            out.insert(format!("packages/{name}/{version}"), super::packages::digest(package));
        }
    }

    // The records the route, the keeps and the hand-offs name.
    for chooser in at(d, "route.chooses-by").and_then(Node::as_list).into_iter().flatten() {
        if let Some(scorer) = chooser.get("scorer").and_then(text_of) {
            add_record(&mut out, "scorers", &scorer);
        }
    }
    for (_, keep) in d.get("keeps").and_then(Node::as_map).into_iter().flatten() {
        for (_, tier) in keep.node.get("tiers").and_then(Node::as_map).into_iter().flatten() {
            if let Some(store) = tier.node.get("store").and_then(text_of) {
                add_record(&mut out, "stores", &store);
            }
        }
    }
    for (_, h) in d.get("hand-offs").and_then(Node::as_map).into_iter().flatten() {
        for transport in words(h.node.get("over")) {
            add_record(&mut out, "transports", &transport);
        }
    }

    // The render targets it covers and the substrate each names: what a
    // render on them reads.
    for target in targets {
        add_record(&mut out, "render-targets", target);
        if let Some(substrate) = cat.records("render-targets", target).and_then(|r| r.get("substrate")).and_then(text_of) {
            add_record(&mut out, "substrates", &substrate);
        }
    }

    // The specification compiled into `pact`.
    out.insert("spec/schema.yaml".into(), text_digest(SPEC_SCHEMA, "spec/schema.yaml"));
    out.insert("spec/serving-fit.yaml".into(), text_digest(SPEC_SERVING_FIT, "spec/serving-fit.yaml"));
    out.insert("spec/hardware-fit.yaml".into(), text_digest(SPEC_HARDWARE_FIT, "spec/hardware-fit.yaml"));
    out.insert("spec/serving-change.yaml".into(), text_digest(SPEC_SERVING_CHANGE, "spec/serving-change.yaml"));
    out.insert("spec/serving-gate.yaml".into(), text_digest(SPEC_SERVING_GATE, "spec/serving-gate.yaml"));
    out
}

/// The row of the catalogue's `models:` that `name` names: the row of that
/// name, else the one row that lists it under `also-known-as:` (the first by
/// name, should two). Keyed by the row's own name, so a pool that writes an
/// alias and one that writes the name are locked to the same row.
fn model_row<'a>(cat: &Catalogue<'a>, name: &str) -> Option<(String, &'a Node)> {
    if let Some(row) = cat.model(name) {
        return Some((name.to_string(), row));
    }
    let mut by_alias: Vec<(&String, &'a Node)> = cat
        .models()?
        .iter()
        .filter(|(_, e)| words(e.node.get("also-known-as")).iter().any(|a| a == name))
        .map(|(k, e)| (k, &e.node))
        .collect();
    by_alias.sort_by(|a, b| a.0.cmp(b.0));
    by_alias.first().map(|(k, row)| ((*k).clone(), *row))
}

fn body(lock: &Lock) -> serde_json::Value {
    let inputs: serde_json::Map<String, serde_json::Value> = lock
        .inputs
        .iter()
        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
        .collect();
    let needs: serde_json::Map<String, serde_json::Value> = lock
        .needs
        .iter()
        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
        .collect();
    serde_json::json!({
        "lock-version": lock.lock_version,
        "deployment": lock.deployment,
        "inputs": inputs,
        "compiler": {"version": lock.compiler.version, "digest": lock.compiler.digest},
        "needs": needs,
    })
}

/// `sha256:` over the canonical form of everything in `lock` but its digest.
pub fn digest_of(lock: &Lock) -> String {
    json::digest_of(&body(lock))
}

/// The lock of `merged` as it stands now, for the render targets it
/// [`covers`]. `authored` is the catalogue as its files say it, before
/// packages are merged ([`super::Checked::authored`]).
pub fn compute(cat: &Catalogue, authored: &Node, merged: &Merged, compiler: &CompilerId) -> Lock {
    compute_on(cat, authored, merged, compiler, &covers(cat, merged))
}

/// [`compute`], for the render targets `targets`.
pub fn compute_on(cat: &Catalogue, authored: &Node, merged: &Merged, compiler: &CompilerId, targets: &BTreeSet<String>) -> Lock {
    let written = authored
        .get("deployments")
        .and_then(|d| d.get(&merged.name))
        .unwrap_or(&merged.node);
    let mut lock = Lock {
        lock_version: LOCK_VERSION,
        deployment: deployment_digest(cat.schema, written),
        inputs: inputs_on(cat, merged, targets),
        compiler: compiler.clone(),
        needs: needs(),
        digest: String::new(),
    };
    lock.digest = digest_of(&lock);
    lock
}

/// The lock a deployment carries (`deployments/<d>/lock.yaml`, read as its
/// `lock:`), if it has one.
pub fn read(deployment: &Node) -> Option<Lock> {
    let l = deployment.get("lock")?;
    let text = |key: &str| l.get(key).and_then(text_of).unwrap_or_default();
    Some(Lock {
        lock_version: match l.get("lock-version").map(|n| &n.value) {
            Some(pact_doc::Value::Int(i)) => *i,
            _ => 0,
        },
        deployment: text("deployment"),
        inputs: l
            .get("inputs")
            .and_then(Node::as_map)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, e)| text_of(&e.node).map(|v| (k.clone(), v)))
                    .collect()
            })
            .unwrap_or_default(),
        compiler: CompilerId {
            version: at(l, "compiler.version").and_then(text_of).unwrap_or_default(),
            digest: at(l, "compiler.digest").and_then(text_of).unwrap_or_default(),
        },
        needs: l
            .get("needs")
            .and_then(Node::as_map)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, e)| text_of(&e.node).map(|v| (k.clone(), v)))
                    .collect()
            })
            .unwrap_or_default(),
        digest: text("digest"),
    })
}

fn quoted(s: &str) -> String {
    serde_json::Value::String(s.to_string()).to_string()
}

/// `lock.yaml`'s text: the header, then every field in one order, every
/// string double-quoted, inputs sorted. The same lock always prints the same
/// bytes.
pub fn print(lock: &Lock) -> String {
    let mut out = String::from(HEADER);
    out.push_str(&format!("lock-version: {}\n", lock.lock_version));
    out.push_str(&format!("deployment: {}\n", quoted(&lock.deployment)));
    if lock.inputs.is_empty() {
        out.push_str("inputs: {}\n");
    } else {
        out.push_str("inputs:\n");
        for (k, v) in &lock.inputs {
            out.push_str(&format!("  {}: {}\n", quoted(k), quoted(v)));
        }
    }
    out.push_str("compiler:\n");
    out.push_str(&format!("  version: {}\n", quoted(&lock.compiler.version)));
    out.push_str(&format!("  digest: {}\n", quoted(&lock.compiler.digest)));
    if lock.needs.is_empty() {
        out.push_str("needs: {}\n");
    } else {
        out.push_str("needs:\n");
        for (k, v) in &lock.needs {
            // A plain word unquoted, as `compiler:`'s keys are, so only an
            // input's line starts with a quote.
            let key = if !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') { k.clone() } else { quoted(k) };
            out.push_str(&format!("  {key}: {}\n", quoted(v)));
        }
    }
    out.push_str(&format!("digest: {}\n", quoted(&lock.digest)));
    out
}

/// One way a written lock no longer matches what it names: an input whose
/// digest moved (`was` and `now`), appeared (`was` none) or went (`now`
/// none). `lock-version`, `deployment` and `compiler` are reported the same
/// way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stale {
    pub what: String,
    pub was: Option<String>,
    pub now: Option<String>,
}

/// Everything that differs between the lock written and the lock as it
/// stands now: inputs in path order, then the lock's version, the
/// deployment, the compiler, then what it needs.
pub fn stale(written: &Lock, now: &Lock) -> Vec<Stale> {
    let mut out = Vec::new();
    let keys: std::collections::BTreeSet<&String> = written.inputs.keys().chain(now.inputs.keys()).collect();
    for k in keys {
        let (was, is) = (written.inputs.get(k), now.inputs.get(k));
        if was != is {
            out.push(Stale {
                what: k.clone(),
                was: was.cloned(),
                now: is.cloned(),
            });
        }
    }
    if written.lock_version != now.lock_version {
        out.push(Stale {
            what: "lock-version".into(),
            was: Some(written.lock_version.to_string()),
            now: Some(now.lock_version.to_string()),
        });
    }
    if written.deployment != now.deployment {
        out.push(Stale {
            what: "deployment".into(),
            was: Some(written.deployment.clone()),
            now: Some(now.deployment.clone()),
        });
    }
    if written.compiler != now.compiler {
        out.push(Stale {
            what: "compiler".into(),
            was: Some(written.compiler.digest.clone()),
            now: Some(now.compiler.digest.clone()),
        });
    }
    if written.needs != now.needs {
        let said = |m: &BTreeMap<String, String>| m.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ");
        out.push(Stale {
            what: "needs".into(),
            was: Some(said(&written.needs)),
            now: Some(said(&now.needs)),
        });
    }
    out
}

/// What restoring `what` means, for a fix line: the file to put back, or the
/// `pact` to check with when it is compiled in.
fn restore(deployment: &str, what: &str) -> String {
    match what {
        "deployment" => format!("restore `deployments/{deployment}/deployment.yaml` as it was locked"),
        "compiler" | "needs" => "check it with the `pact` that locked it".to_string(),
        "lock-version" => format!("nothing else: this `pact` reads and writes lock-version {LOCK_VERSION} only"),
        _ if what.starts_with("spec/") => format!("check it with the `pact` whose `{what}` it was locked against"),
        _ => match what.split_once('#') {
            Some((file, row)) => format!(
                "restore the row '{}' of `{file}` as it was",
                row.rsplit('/').next().unwrap_or(row)
            ),
            None if what.starts_with("packages/") => {
                format!("restore `{what}/` as it was (a published version never changes)")
            }
            None => format!("restore '{what}' as it was"),
        },
    }
}

/// The refusal one stale entry draws, at the lock file: what moved, its digest
/// in the lock and its digest now, and the two ways out.
pub fn stale_diagnostic(deployment: &str, span: Span, s: &Stale) -> Diagnostic {
    let what = &s.what;
    let message = match (&s.was, &s.now) {
        (Some(was), Some(now)) if what == "lock-version" => format!(
            "Deployment '{deployment}' is locked with lock-version {was}, and this `pact` writes \
             lock-version {now}: it cannot say what that lock names."
        ),
        (Some(was), Some(now)) => format!(
            "Deployment '{deployment}' is locked against '{what}' at {was}, and it is now {now}: \
             the revision no longer matches what it names."
        ),
        (None, Some(now)) => format!(
            "Deployment '{deployment}' now reads '{what}' ({now}), which its lock does not name: \
             the revision no longer matches what it names."
        ),
        (Some(was), None) => format!(
            "Deployment '{deployment}' is locked against '{what}' at {was}, and it is gone: the \
             revision no longer matches what it names."
        ),
        (None, None) => format!("Deployment '{deployment}''s lock does not read."),
    };
    let restore = match (&s.was, &s.now) {
        (None, Some(_)) => format!("take out what made it read '{what}'"),
        _ => restore(deployment, what),
    };
    Diagnostic::error(
        STALE,
        span,
        message,
        format!("Run `pact check --lock deployments/{deployment}` to make a new revision, or {restore}."),
    )
}

/// Where in a written lock one stale entry is: the input's own line when the
/// lock names it, else the field it belongs under; `None` when the lock has
/// no such line (the caller then points at the lock).
pub fn stale_span(lock: &Node, s: &Stale) -> Option<Span> {
    let inputs = lock.get("inputs").and_then(Node::as_map);
    match s.what.as_str() {
        "lock-version" | "deployment" | "compiler" | "needs" => span_of(lock, &s.what),
        what => inputs
            .and_then(|m| m.get(what))
            .map(|e| e.key_span.clone())
            .or_else(|| span_of(lock, "inputs")),
    }
}

/// Whether `file` (as the loader named it) is `deployments/<deployment>/lock.yaml`.
pub fn is_the_lock_file(file: &str, deployment: &str) -> bool {
    let file = file.replace('\\', "/");
    let own = format!("deployments/{deployment}/{FILE}");
    file == own || file.ends_with(&format!("/{own}"))
}

/// The catalogue-relative name of `file`: from its `deployments/`,
/// `packages/` or other top folder on, for a message that reads the same
/// wherever the catalogue is.
fn relative(file: &str) -> String {
    let file = file.replace('\\', "/");
    for top in ["deployments/", "packages/"] {
        if let Some(i) = file.rfind(top) {
            return file[i..].to_string();
        }
    }
    file
}

/// `serving/a-lock-written-by-hand` for a lock `pact check --lock` did not
/// write: one written anywhere but `lock.yaml` beside the deployment, or one
/// whose `digest:` is not the digest of what it holds. `true` when the lock
/// is not one at all (written elsewhere), so nothing else is said of it.
fn by_hand(m: &Merged, key_span: &Span, node: &Node, written: &Lock, diags: &mut Diagnostics) -> bool {
    let name = &m.name;
    let file = key_span.file.as_str();
    if !is_the_lock_file(file, name) {
        let shown = relative(file);
        diags.push(Diagnostic::error(
            BY_HAND,
            key_span.clone(),
            format!(
                "Deployment '{name}' has its lock written in `{shown}`. A lock is written by \
                 `pact check --lock` into `deployments/{name}/{FILE}` beside the deployment, \
                 from the digests of what it was checked against, and never by hand."
            ),
            format!("Take `lock:` out of `{shown}`, then run `pact check --lock deployments/{name}`."),
        ));
        return true;
    }
    let holds = digest_of(written);
    if holds != written.digest {
        let span = span_of(node, "digest").unwrap_or_else(|| key_span.clone());
        let says = if written.digest.is_empty() { "no digest".to_string() } else { format!("the digest {}", written.digest) };
        diags.push(Diagnostic::error(
            BY_HAND,
            span,
            format!(
                "The lock of deployment '{name}' says {says}, and what it holds digests to \
                 {holds}: it was changed after `pact check --lock` wrote it, so it no longer says \
                 which revision was checked."
            ),
            format!(
                "Run `pact check --lock deployments/{name}` to write it again from what the \
                 catalogue holds, or restore `deployments/{name}/{FILE}` as it was written."
            ),
        ));
    }
    false
}

/// For every locked deployment: `serving/a-lock-written-by-hand` for a lock
/// `pact check --lock` did not write, and `serving/a-stale-lock` for every
/// input that moved, appeared or went, and for a lock-version this `pact`
/// does not write. The deployment's own digest and the compiler are held by
/// the caller that knows them (the command line), since a check knows
/// neither the deployment as written nor which compiler will read it.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for m in merged.iter().filter(|m| !m.is_fixture) {
        let Some(entry) = m.node.as_map().and_then(|map| map.get("lock")) else {
            continue;
        };
        let Some(written) = read(&m.node) else {
            continue;
        };
        if by_hand(m, &entry.key_span, &entry.node, &written, diags) {
            continue;
        }
        let now = Lock {
            lock_version: LOCK_VERSION,
            inputs: inputs(cat, m),
            ..written.clone()
        };
        for s in stale(&written, &now) {
            let span = stale_span(&entry.node, &s).unwrap_or_else(|| entry.key_span.clone());
            diags.push(stale_diagnostic(&m.name, span, &s));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock() -> Lock {
        let mut l = Lock {
            lock_version: LOCK_VERSION,
            deployment: "sha256:d".into(),
            inputs: [("engines/b".to_string(), "sha256:2".to_string()), ("catalog.yaml#models/m".to_string(), "sha256:1".to_string())]
                .into_iter()
                .collect(),
            compiler: CompilerId {
                version: "0.1.0".into(),
                digest: "sha256:c".into(),
            },
            needs: needs(),
            digest: String::new(),
        };
        l.digest = digest_of(&l);
        l
    }

    #[test]
    fn a_lock_prints_the_same_bytes_and_reads_back_as_itself() {
        let l = lock();
        let text = print(&l);
        assert_eq!(text, print(&l.clone()));
        assert!(text.starts_with(HEADER));
        let i = text.find("catalog.yaml#models/m").unwrap();
        let j = text.find("engines/b").unwrap();
        assert!(i < j, "inputs are sorted:\n{text}");
        let doc = pact_doc::parse_yaml(&format!("lock:\n{}", text.lines().filter(|l| !l.starts_with('#')).map(|l| format!("  {l}\n")).collect::<String>()), camino::Utf8Path::new("d.yaml")).unwrap();
        assert_eq!(read(&doc), Some(l));
    }

    #[test]
    fn what_moved_appeared_or_went_is_named() {
        let was = lock();
        let mut now = was.clone();
        now.inputs.insert("engines/b".into(), "sha256:3".into());
        now.inputs.remove("catalog.yaml#models/m");
        now.inputs.insert("records/scorers/load".into(), "sha256:4".into());
        let moved = stale(&was, &now);
        let names: Vec<&str> = moved.iter().map(|s| s.what.as_str()).collect();
        assert_eq!(names, ["catalog.yaml#models/m", "engines/b", "records/scorers/load"]);
        assert!(stale(&was, &was).is_empty());
        assert_ne!(digest_of(&was), digest_of(&now));
    }

    /// Mutation, measured: `model_row` answering only `cat.model(name)`
    /// fails this test (the row a pool names by its alias goes unlocked);
    /// `inputs` reading a setting with `text_of` alone fails it on the second
    /// artefact.
    #[test]
    fn a_row_named_by_its_alias_and_artefacts_in_a_list_are_inputs() {
        const SPEC: &str = include_str!("../../../../spec/schema.yaml");
        let mut diags = Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(SPEC, &mut diags);
        let root = pact_doc::parse_yaml(
            "models:\n  row-b: {also-known-as: [alias-b]}\n  row-a: {also-known-as: [alias-b]}\n  row-c: {}\n\
             records:\n  artefacts:\n    one: {}\n    two: {}\n    three: {}\n\
             deployments:\n  d:\n    pools:\n      p:\n        models: [alias-b]\n        settings: {cache: [one, two]}\n",
            camino::Utf8Path::new("catalog.yaml"),
        )
        .unwrap();
        let cat = Catalogue::new(&root, &schema);
        let merged = Merged {
            name: "d".into(),
            node: root.get("deployments").and_then(|d| d.get("d")).unwrap().clone(),
            origin: BTreeMap::new(),
            is_fixture: false,
        };
        let keys: Vec<String> = inputs(&cat, &merged).into_keys().filter(|k| !k.starts_with("spec/")).collect();
        assert_eq!(keys, ["catalog.yaml#models/row-a", "records/artefacts/one", "records/artefacts/two"]);
    }

    /// Mutation, measured: `body` leaving out `needs` fails the digest
    /// assertion; `read` leaving it out fails the round trip; `stale` not
    /// comparing it fails the last assertion; `needs()` saying the resolved
    /// version as `1` fails the first.
    #[test]
    fn what_a_revision_needs_is_printed_read_back_signed_and_compared() {
        let n = needs();
        assert_eq!(n.get("walker-ir").map(String::as_str), Some(RESOLVED_VERSION.to_string().as_str()));
        assert_eq!(n.get("reconciler").map(String::as_str), Some(RECONCILER_VERSION.to_string().as_str()));
        assert_eq!(n.get("schema").map(String::as_str), Some(pact_doc::SPEC_VERSION));
        let l = lock();
        let text = print(&l);
        assert!(text.contains("needs:\n  reconciler: \"1\"\n"), "{text}");
        let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new("deployments/d/lock.yaml")).unwrap();
        let wrapped = pact_doc::parse_yaml(&format!("lock:\n{}", text.lines().filter(|l| !l.starts_with('#')).map(|l| format!("  {l}\n")).collect::<String>()), camino::Utf8Path::new("d.yaml")).unwrap();
        assert_eq!(read(&wrapped).map(|r| r.needs), Some(l.needs.clone()));
        assert!(stale_span(&doc, &Stale { what: "needs".into(), was: None, now: None }).is_some());
        let mut other = l.clone();
        other.needs.insert("walker-ir".into(), "1".into());
        assert_ne!(digest_of(&other), digest_of(&l), "what a revision needs is in its digest");
        let moved = stale(&other, &l);
        assert_eq!(moved.iter().map(|s| s.what.as_str()).collect::<Vec<_>>(), ["needs"]);
    }

    /// Mutation, measured: comparing versions as text (`"10" >= "9"` false)
    /// fails the third assertion; reading a missing piece as met fails the
    /// fourth; ignoring the words before the number (so `other/v9` meets
    /// `pact.dev/v1`) fails the last.
    #[test]
    fn a_control_plane_older_than_what_a_revision_needs_is_named() {
        let n = needs();
        assert!(unmet(&n, &n).is_empty(), "a control plane built with the lock meets it");
        let mut older = n.clone();
        older.insert("walker-ir".into(), "1".into());
        assert_eq!(unmet(&n, &older), vec![Unmet { piece: "walker-ir".into(), needs: RESOLVED_VERSION.to_string(), has: Some("1".into()) }]);
        assert!(version_meets("10", "9"));
        let mut missing = n.clone();
        missing.remove("reconciler");
        assert_eq!(unmet(&n, &missing).iter().map(|u| u.piece.as_str()).collect::<Vec<_>>(), ["reconciler"]);
        assert!(version_meets("pact.dev/v2", "pact.dev/v1") && !version_meets("pact.dev/v1", "pact.dev/v2"));
        assert!(!version_meets("other/v9", "pact.dev/v1"));
    }

    /// Mutation, measured: `inputs_moved` ignoring `keep` fails the first
    /// assertion; comparing keys only fails the second.
    #[test]
    fn the_inputs_that_moved_are_read_from_two_locks() {
        let was: BTreeMap<String, String> = [("engines/e", "sha256:a"), ("clusters/c", "sha256:c")].into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        let mut now = was.clone();
        now.insert("clusters/c".into(), "sha256:d".into());
        assert!(inputs_moved(&was, &now, |k| k.starts_with("engines/")).is_empty());
        now.insert("engines/e".into(), "sha256:b".into());
        assert_eq!(inputs_moved(&was, &now, |k| k.starts_with("engines/")), ["engines/e"]);
    }

    /// Mutation, measured: leaving either new spec file out of `inputs`
    /// fails this test.
    #[test]
    fn the_change_and_gate_tables_are_inputs_of_every_revision() {
        const SPEC: &str = include_str!("../../../../spec/schema.yaml");
        let mut diags = Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(SPEC, &mut diags);
        let root = pact_doc::parse_yaml("deployments:\n  d: {}\n", camino::Utf8Path::new("catalog.yaml")).unwrap();
        let cat = Catalogue::new(&root, &schema);
        let merged = Merged {
            name: "d".into(),
            node: root.get("deployments").and_then(|d| d.get("d")).unwrap().clone(),
            origin: BTreeMap::new(),
            is_fixture: false,
        };
        let keys: Vec<String> = inputs(&cat, &merged).into_keys().collect();
        for f in ["spec/serving-change.yaml", "spec/serving-gate.yaml"] {
            assert!(keys.iter().any(|k| k == f), "{f} in {keys:?}");
        }
        assert!(serving_change().is_some_and(|n| n.get("classes").is_some()));
        assert!(serving_gate().is_some_and(|n| n.get("minimum-cases").is_some()));
    }

    /// Mutation, measured: `stale` leaving out `lock-version` fails this test.
    #[test]
    fn a_lock_of_another_version_is_stale_like_an_input() {
        let was = lock();
        let now = Lock { lock_version: LOCK_VERSION + 1, ..was.clone() };
        let moved = stale(&was, &now);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].what, "lock-version");
        let d = stale_diagnostic("d", Span::whole_file("deployments/d/lock.yaml"), &moved[0]);
        assert!(d.message.contains("lock-version 1") && d.message.contains("lock-version 2"), "{}", d.message);
    }

    #[test]
    fn a_stale_entry_is_found_at_its_own_line_of_the_lock() {
        let text = print(&lock());
        let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new("deployments/d/lock.yaml")).unwrap();
        let line = |what: &str, was: Option<&str>| {
            stale_span(&doc, &Stale { what: what.into(), was: was.map(str::to_string), now: None }).map(|s| s.line)
        };
        let at = |needle: &str| text.lines().position(|l| l.contains(needle)).map(|i| i + 1);
        assert_eq!(line("engines/b", Some("sha256:2")), at("\"engines/b\""));
        assert_eq!(line("catalog.yaml#models/m", Some("sha256:1")), at("\"catalog.yaml#models/m\""));
        assert_eq!(line("records/scorers/new", None), at("inputs:"), "one the lock does not name: its `inputs:`");
        assert_eq!(line("deployment", None), at("deployment:"));
        assert_eq!(line("compiler", None), at("compiler:"));
    }

    #[test]
    fn only_the_file_beside_the_deployment_is_its_lock() {
        assert!(is_the_lock_file("deployments/d/lock.yaml", "d"));
        assert!(is_the_lock_file("/x/y/deployments/d/lock.yaml", "d"));
        assert!(is_the_lock_file("x\\deployments\\d\\lock.yaml", "d"));
        assert!(!is_the_lock_file("/x/deployments/d/deployment.yaml", "d"));
        assert!(!is_the_lock_file("/x/deployments/e/lock.yaml", "d"));
        assert!(!is_the_lock_file("/x/deployments/dd/lock.yaml", "d"));
        assert!(!is_the_lock_file("/x/packages/p/1/lock.yaml", "d"));
    }

    #[test]
    fn each_kind_of_input_says_how_it_is_restored() {
        assert!(restore("d", "deployment").contains("`deployments/d/deployment.yaml`"));
        assert!(restore("d", "catalog.yaml#models/m").contains("the row 'm' of `catalog.yaml`"));
        assert!(restore("d", "packages/p/2").contains("`packages/p/2/`"));
        assert!(restore("d", "spec/schema.yaml").contains("the `pact` whose `spec/schema.yaml`"));
        assert!(restore("d", "compiler").contains("the `pact` that locked it"));
        assert!(restore("d", "engines/e").contains("'engines/e'"));
    }
}
