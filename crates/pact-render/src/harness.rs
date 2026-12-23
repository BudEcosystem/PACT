//! **The render harness**: the generic rules every render is held to (plan
//! §5.4).
//!
//! 1. **One slice per target.** Each field of the fields table goes to the
//!    first target in the set whose record carries it in the mode asked for
//!    (or, with none asked for, in its first mode); the renderer sees the
//!    whole resolved deployment and the set of fields assigned to it.
//! 2. **Mode fallback.** With no mode asked for, a target tries its record's
//!    modes in order and the first that renders with no refusal is chosen;
//!    the refusals of the earlier ones are reported (`why-not`), and what the
//!    chosen mode loses against the first: the record's `loses:` and every
//!    field the first would have read that the chosen one leaves unrendered
//!    or carried.
//! 3. **Coverage.** Afterwards every field is consumed by the compiler, read
//!    by the target it was assigned to, unrendered, carried, or refused. A
//!    field nothing covers is unrendered when it is `best-effort`, and refused
//!    (`serving/an-unrenderable-required-field`) when it is `never`; a
//!    `never` field a renderer lists as unrendered is refused the same way.
//!    A field carried by a thin piece the site's profile does not run, or
//!    that no row of `spec/serving-fit.yaml` `carriers:` lets that piece
//!    carry, is `serving/a-thin-piece-this-site-does-not-run`.
//! 4. **Never fields left out** are in the fields table with their
//!    `absent-means:` already (`pact_loader::serving::resolved::fields`).
//! 5. **Co-writers.** Every controller of the target's own whose `touches`
//!    meets a field the target reads is turned off by the render, or the
//!    render is refused (`serving/a-co-writer-left-writing`).
//! 6. **Refusals are diagnostics** ([`crate::contract::Refusal::to_diagnostic`]).
//! 7. **Research** engines and packages are never bound
//!    (`serving/a-research-deployment-is-never-bound`).
//! 8. **Determinism.** Objects sorted by (phase of their first op, target,
//!    kind, name), ops by (phase, object), every list by its key. A renderer
//!    is given no clock, environment or filesystem.

use std::collections::{BTreeMap, BTreeSet};

use pact_doc::Node;
use pact_loader::serving::lock::serving_fit;
use pact_loader::serving::resolved::FieldFact;
use pact_loader::serving::{text_of, words};

use crate::contract::*;
use crate::launch;
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::Writer;

pub const UNRENDERABLE: &str = "serving/an-unrenderable-required-field";
pub const THIN_PIECE: &str = "serving/a-thin-piece-this-site-does-not-run";
pub const CO_WRITER: &str = "serving/a-co-writer-left-writing";
pub const RESEARCH: &str = "serving/a-research-deployment-is-never-bound";
/// A renderer that reads a field its record's mode does not say it carries:
/// the record and the renderer disagree.
pub const OUTSIDE_THE_MODE: &str = "serving/a-read-the-mode-does-not-carry";

/// Whether field `path` is named by `pattern`: dotted, `*` one segment, `**`
/// any number of them; a pattern names every field below what it names.
pub fn matches(pattern: &str, path: &str) -> bool {
    fn go(p: &[&str], s: &[&str]) -> bool {
        match p.split_first() {
            None => true,
            Some((&"**", rest)) => (0..=s.len()).any(|k| go(rest, &s[k..])),
            Some((seg, rest)) => s.split_first().is_some_and(|(first, tail)| (*seg == "*" || seg == first) && go(rest, tail)),
        }
    }
    let p: Vec<&str> = pattern.split('.').filter(|x| !x.is_empty()).collect();
    let s: Vec<&str> = path.split('.').filter(|x| !x.is_empty()).collect();
    go(&p, &s)
}

/// One row of `spec/serving-fit.yaml` `carriers:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarrierRow {
    pub piece: Piece,
    pub carries: Vec<String>,
    /// Empty: any bind time.
    pub bound_at: Vec<String>,
}

/// The `carriers:` rows.
pub fn carriers() -> Vec<CarrierRow> {
    serving_fit()
        .and_then(|t| t.get("carriers").and_then(Node::as_list).map(<[Node]>::to_vec))
        .unwrap_or_default()
        .iter()
        .filter_map(|row| {
            Some(CarrierRow {
                piece: Piece::from_word(&row.get("piece").and_then(text_of)?)?,
                carries: words(row.get("carries")),
                bound_at: words(row.get("bound-at")),
            })
        })
        .collect()
}

/// Whether some row lets `piece` carry `field`.
pub fn piece_carries(rows: &[CarrierRow], piece: Piece, field: &FieldFact) -> bool {
    rows.iter().any(|r| {
        r.piece == piece
            && (r.bound_at.is_empty() || r.bound_at.contains(&field.bound_at))
            && r.carries.iter().any(|p| matches(p, &field.path))
    })
}

fn owed(f: &FieldFact) -> bool {
    !f.consumed_by_compiler
}

/// The modes a request tries, in order.
fn modes_of(req: &Request) -> Vec<Mode> {
    if let Some(m) = req.mode {
        return vec![m];
    }
    let theirs = req.renderer.modes();
    let ordered: Vec<Mode> = req.record.mode_order().into_iter().filter(|m| theirs.contains(m)).collect();
    if ordered.is_empty() { theirs.to_vec() } else { ordered }
}

/// The fields each target of the set is given (rule 1).
pub fn assign(resolved: &ResolvedDeployment, set: &[Request]) -> Vec<BTreeSet<String>> {
    let mut out = vec![BTreeSet::new(); set.len()];
    for f in resolved.fields.iter().filter(|f| owed(f)) {
        for (i, req) in set.iter().enumerate() {
            let Some(mode) = modes_of(req).first().copied() else {
                continue;
            };
            let carried = req.record.mode(mode).is_some_and(|m| m.carries.iter().any(|p| matches(p, &f.path)));
            if carried {
                out[i].insert(f.path.clone());
                break;
            }
        }
    }
    out
}

fn research(resolved: &ResolvedDeployment) -> Option<Refusal> {
    let engine = resolved.pools.iter().find(|p| p.engine.kind == "research");
    let package = resolved.packages.iter().find(|p| p.status == "research");
    let (what, path) = match (engine, package) {
        (Some(p), _) => (format!("pool '{}' runs engine '{}', which exists only in a paper", p.name, p.engine.name), format!("pools.{}.engine", p.name)),
        (None, Some(p)) => (format!("it uses package '{}@{}', which exists only in a paper", p.name, p.version), "uses".to_string()),
        (None, None) => return None,
    };
    Some(
        Refusal::new(
            RESEARCH,
            format!("deployment '{}' is research: {what}", resolved.deployment),
            "engines and packages that are released or run as a service".to_string(),
            "a research deployment is checked and never bound".to_string(),
            "Keep it for checking, and render a deployment of released engines and packages.".to_string(),
        )
        .on(path),
    )
}

/// Render `set` over `resolved` for a site whose profile runs `profile`.
pub fn render(resolved: &ResolvedDeployment, lock: &Lock, set: &[Request], profile: &[Piece]) -> RenderSet {
    let rows = carriers();
    let assigned = assign(resolved, set);
    let unassigned: BTreeSet<String> = resolved
        .fields
        .iter()
        .filter(|f| owed(f) && !assigned.iter().any(|a| a.contains(&f.path)))
        .map(|f| f.path.clone())
        .collect();
    let research = research(resolved);
    let mut order: Vec<usize> = (0..set.len()).collect();
    order.sort_by_key(|i| set[*i].renderer.kind());
    let mut wanted: Vec<PodLabel> = Vec::new();
    let mut results: BTreeMap<usize, Rendered> = BTreeMap::new();
    for i in order {
        let req = &set[i];
        let mut attempts: Vec<Rendered> = Vec::new();
        for mode in modes_of(req) {
            let slice = Slice {
                resolved,
                target: &req.target,
                record: &req.record,
                substrate: req.substrate.as_ref(),
                mode,
                assigned: assigned[i].clone(),
                unassigned: unassigned.clone(),
                wanted_pod_labels: wanted.clone(),
                profile: profile.to_vec(),
            };
            let mut w = Writer::new(&resolved.deployment, &req.target, mode, &req.record, req.substrate.as_ref());
            w.stamp = crate::names::stamp(resolved, lock);
            match &research {
                Some(r) => w.refuse(r.clone()),
                None => req.renderer.render(&slice, lock, mode, &mut w),
            }
            let done = finish(resolved, req, mode, w, profile, &rows);
            let clean = done.refusals.is_empty();
            attempts.push(done);
            if clean {
                break;
            }
        }
        let Some(mut chosen) = attempts.pop() else {
            continue;
        };
        chosen.why_not = attempts.iter().map(|a| (a.mode, a.refusals.clone())).collect();
        let mut loses: Vec<String> = req.record.mode(chosen.mode).map(|m| m.loses.clone()).unwrap_or_default();
        if let Some(first) = attempts.first() {
            for path in &first.reads {
                if let Some(u) = chosen.unrendered.iter().find(|u| matches(&u.path, path)) {
                    loses.push(format!("{path}: unrendered ({})", u.why));
                } else if let Some(c) = chosen.carried.iter().find(|c| matches(&c.path, path)) {
                    loses.push(format!("{path}: carried by {}", c.by.word()));
                }
            }
        }
        loses.dedup();
        chosen.loses = loses;
        if req.renderer.kind() == TargetKind::Gateway {
            wanted.extend(chosen.wanted_pod_labels.iter().cloned());
        }
        results.insert(i, chosen);
    }
    let mut targets: Vec<Rendered> = results.into_values().collect();
    cover(resolved, &assigned, set, &mut targets);
    for t in &mut targets {
        tidy(t);
    }
    RenderSet {
        deployment: resolved.deployment.clone(),
        revision: lock.short(),
        targets,
    }
}

fn field_at(resolved: &ResolvedDeployment, path: &str) -> Option<String> {
    resolved
        .fields
        .iter()
        .find(|f| f.path == path || matches(path, &f.path))
        .and_then(|f| f.at.clone())
}

/// Why a device request that asks for part of a device is not read.
pub const SHARE_NOT_ASKED: &str = "a share of a device is not asked for: each process asks for whole devices by the class's name, and the class names none to ask for a share by (`on-system:`)";

/// Why no bound on a count is written where something else moves it.
pub const COUNTED_OUTSIDE: &str = "something outside `pact` moves the counts (`replicas.counted-by: outside`), so none is written and no bound is held";

/// The share of a device each member of `pool` asks for, where it asks for one.
fn pool_share(pool: &pact_loader::serving::resolved::PoolNode) -> Option<f64> {
    pool.assignment.iter().filter_map(|g| g.share).reduce(f64::max)
}

/// The device requests of the pools this target read (`runs-on.devices`)
/// that ask for a `share:` of a device. Where the class names what a share is
/// asked for by on this system (`on-system:`) and the render wrote it
/// ([`Writer::share`]), the field is read; everywhere else it is left
/// unrendered, said so, whatever the renderer said of it, and whole devices
/// are asked for instead. Where that is more of them than
/// `replicas.devices-at-most`, the target is refused.
fn shares(resolved: &ResolvedDeployment, target: &str, w: &mut Writer) {
    let mut shared: Vec<&str> = Vec::new();
    for pool in resolved.pools.iter().filter(|p| !p.outside) {
        let path = format!("pools.{}.runs-on.devices", pool.name);
        let asks = resolved
            .field(&path)
            .and_then(|f| f.value.as_array())
            .is_some_and(|d| d.iter().any(|x| x.get("share").is_some()));
        let spoken = w.reads.iter().any(|r| matches(r, &path)) || w.unrendered.iter().any(|u| matches(&u.path, &path));
        if asks && spoken && w.shares.get(&pool.name) != Some(&true) {
            w.unrendered.retain(|u| u.path != path);
            w.unrendered(&path, SHARE_NOT_ASKED);
            shared.push(&pool.name);
        }
    }
    if shared.is_empty() {
        return;
    }
    let bound = resolved
        .field("replicas.devices-at-most")
        .and_then(|f| f.value.as_u64().or_else(|| f.value.as_str()?.trim().parse::<u64>().ok()));
    let Some(bound) = bound else { return };
    let whole: u64 = resolved
        .pools
        .iter()
        .filter(|p| !p.outside)
        .map(|p| {
            let floor = p.replicas.as_ref().and_then(|r| r.at_least).map_or(1, |n| u64::try_from(n).unwrap_or(0));
            let member = if p.unit.members.is_empty() {
                p.unit.pods.max(1) * p.unit.devices_per_pod
            } else {
                p.unit.members.iter().map(|m| m.pods.max(1) * m.devices_per_pod).sum()
            };
            let members = floor.saturating_mul(member);
            // A pool whose share is asked for takes no more than that share.
            let share = pool_share(p).filter(|_| w.shares.get(&p.name) == Some(&true));
            share.map_or(members as f64, |s| members as f64 * s)
        })
        .sum::<f64>()
        .ceil() as u64;
    if whole > bound {
        let named = shared.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", ");
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("pool(s) {named} ask for a share of a device, {target} gives each process whole ones, and the smallest counts then take {whole} devices"),
                format!("{bound} device(s) or fewer (`replicas.devices-at-most`)"),
                format!("{target} has no place for a share"),
                "Raise `replicas.devices-at-most`, ask for whole devices, or put the works that share a device into one pool.".to_string(),
            )
            .on("replicas.devices-at-most"),
        );
    }
}

/// The fields the shared launch and pod template wrote ([`Writer::wrote`]) are
/// read, whatever the renderer said of them: it decides only what is its own.
/// A field the engine's record has no arguments for keeps what was said of
/// it, with that as why.
fn written_for_all(resolved: &ResolvedDeployment, record: &TargetRecord, mode: Mode, w: &mut Writer) {
    let carries = record.mode(mode).map(|m| m.carries.clone()).unwrap_or_default();
    let wrote: BTreeSet<String> = std::mem::take(&mut w.wrote).into_iter().filter(|p| resolved.field(p).is_some() && carries.iter().any(|c| matches(c, p))).collect();
    if w.counts_left {
        let spoken: BTreeSet<String> = {
            let said: Vec<&String> = w.reads.iter().chain(w.unrendered.iter().map(|u| &u.path)).chain(w.carried.iter().map(|c| &c.path)).filter(|p| p.starts_with("replicas")).collect();
            resolved.fields.iter().filter(|f| f.path.starts_with("replicas.") && said.iter().any(|p| matches(p, &f.path))).map(|f| f.path.clone()).collect()
        };
        w.reads.retain(|p| !p.starts_with("replicas"));
        w.unrendered.retain(|u| !u.path.starts_with("replicas"));
        w.carried.retain(|c| !c.path.starts_with("replicas"));
        for path in spoken {
            if path == "replicas.counted-by" {
                w.read(&path);
            } else {
                w.unrendered(&path, COUNTED_OUTSIDE);
            }
        }
    }
    // A pattern said of several fields is said of each left.
    let left = |path: &str| -> Option<Vec<String>> {
        let held: Vec<String> = resolved.fields.iter().filter(|f| matches(path, &f.path)).map(|f| f.path.clone()).collect();
        held.iter().any(|p| wrote.contains(p)).then(|| held.into_iter().filter(|p| !wrote.contains(p)).collect())
    };
    let unrendered = std::mem::take(&mut w.unrendered);
    for u in unrendered {
        match left(&u.path) {
            Some(rest) => w.unrendered.extend(rest.into_iter().map(|path| Unrendered { path, why: u.why.clone() })),
            None => {
                let why = launch::not_added(resolved, &u.path).map_or(u.why, str::to_string);
                w.unrendered.push(Unrendered { path: u.path, why });
            }
        }
    }
    let carried = std::mem::take(&mut w.carried);
    for c in carried {
        match left(&c.path) {
            Some(rest) => w.carried.extend(rest.into_iter().map(|path| Carried { path, by: c.by, why: c.why.clone() })),
            None => w.carried.push(c),
        }
    }
    w.refusals.retain(|r| r.rule != CANNOT_CARRY || !r.path.as_ref().is_some_and(|p| wrote.contains(p)));
    w.reads.extend(wrote);
}

/// One target's render, held to the per-target rules (2, 3, 5).
fn finish(resolved: &ResolvedDeployment, req: &Request, mode: Mode, mut w: Writer, profile: &[Piece], rows: &[CarrierRow]) -> Rendered {
    let record = &req.record;
    shares(resolved, &req.target, &mut w);
    written_for_all(resolved, record, mode, &mut w);
    let mut refusals = w.refusals;
    let carries: Vec<String> = record.mode(mode).map(|m| m.carries.clone()).unwrap_or_default();

    // What it read, as fields; each held to its mode's `carries:`.
    let mut reads: BTreeSet<String> = BTreeSet::new();
    for pattern in &w.reads {
        for f in resolved.fields.iter().filter(|f| matches(pattern, &f.path)) {
            // Written into what it starts all but its share: not read.
            if w.unrendered.iter().any(|u| u.path == f.path && u.why == SHARE_NOT_ASKED) {
                continue;
            }
            if !carries.iter().any(|c| matches(c, &f.path)) {
                refusals.push(
                    Refusal::new(
                        OUTSIDE_THE_MODE,
                        format!("the renderer for '{}' read '{}' in mode {}", req.target, f.path, mode.word()),
                        format!("'{}' among `modes.{}.carries` in {}", f.path, mode.word(), record.file),
                        format!("that mode carries {}", if carries.is_empty() { "nothing".to_string() } else { carries.join(", ") }),
                        format!("Add the field's pattern to `modes.{}.carries` in {}, or report the renderer.", mode.word(), record.file),
                    )
                    .on(f.path.clone()),
                );
            }
            reads.insert(f.path.clone());
        }
    }

    // A never field is never left unrendered.
    for u in &w.unrendered {
        for f in resolved.fields.iter().filter(|f| matches(&u.path, &f.path) && f.is_never()) {
            refusals.push(
                Refusal::new(
                    UNRENDERABLE,
                    format!("'{}' may never be left to a target's default, and {} in mode {} leaves it out ({})", f.path, req.target, mode.word(), u.why),
                    "a target that writes it, or a thin piece of `pact` that carries it".to_string(),
                    format!("{} does not write it", req.target),
                    format!("Render with a target whose record carries `{}`, or run a piece that carries it.", f.path),
                )
                .on(f.path.clone()),
            );
        }
    }

    // A carried field is carried by a piece the site runs, and one that can.
    for c in &w.carried {
        let fields: Vec<&FieldFact> = resolved.fields.iter().filter(|f| matches(&c.path, &f.path)).collect();
        if !profile.contains(&c.by) {
            refusals.push(
                Refusal::new(
                    THIN_PIECE,
                    format!("'{}' would be carried by the {} for {}, and this site runs no {}", c.path, c.by.word(), req.target, c.by.word()),
                    format!("a site profile whose `runs:` holds `{}`", c.by.word()),
                    format!(
                        "the site runs {}",
                        if profile.is_empty() { "none of them".to_string() } else { profile.iter().map(|p| p.word()).collect::<Vec<_>>().join(", ") }
                    ),
                    format!("Add `{}` to the cluster's profile `runs:`, or render on a target that writes '{}'.", c.by.word(), c.path),
                )
                .on(c.path.clone()),
            );
            continue;
        }
        for f in fields.into_iter().filter(|f| !piece_carries(rows, c.by, f)) {
            refusals.push(
                Refusal::new(
                    THIN_PIECE,
                    format!("'{}' would be carried by the {} for {}, and the {} cannot carry it", f.path, c.by.word(), req.target, c.by.word()),
                    format!("a row of `carriers:` in spec/serving-fit.yaml for the {} that holds it", c.by.word()),
                    format!("the {} carries {}", c.by.word(), rows.iter().filter(|r| r.piece == c.by).flat_map(|r| r.carries.clone()).collect::<Vec<_>>().join(", ")),
                    format!("Render on a target that writes '{}'.", f.path),
                )
                .on(f.path.clone()),
            );
        }
    }

    // Every co-writer that would write what it reads is turned off.
    let disabled: BTreeSet<&str> = w.disabled.iter().map(|c| c.name.as_str()).collect();
    for cw in &record.co_writers {
        let overlaps = reads.iter().any(|r| cw.touches.iter().any(|t| matches(t, r) || matches(r, t)));
        if !overlaps {
            continue;
        }
        let slot_written = cw.disabled_by != "setting"
            || cw.slot.as_ref().is_some_and(|s| w.slots_used.iter().any(|u| u.ends_with(&format!(":{s}"))));
        if !disabled.contains(cw.name.as_str()) || !slot_written {
            refusals.push(
                Refusal::new(
                    CO_WRITER,
                    format!("{}'s own '{}' would write {} beside `pact`", req.target, cw.name, cw.touches.join(", ")),
                    format!("'{}' turned off ({})", cw.name, if cw.disabled_by == "setting" { "its slot set" } else { "its objects omitted" }),
                    "the render leaves it writing".to_string(),
                    "Report this: the renderer must turn off every co-writer of what it writes.".to_string(),
                )
                .at(record.file.clone()),
            );
        }
    }

    for r in &mut refusals {
        if r.at.is_none() {
            r.at = r.path.as_deref().and_then(|p| field_at(resolved, p)).or_else(|| Some(record.file.clone()));
        }
    }

    // Rollout coupling: an object whose workers restart together disturbs
    // every unit any op on it disturbs.
    let mut ops = w.ops;
    if record.rollout_coupling.as_deref() == Some("all-workers") {
        let mut by_object: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for op in &ops {
            by_object.entry(op.object.clone()).or_default().extend(op.disturbs.iter().cloned());
        }
        for op in &mut ops {
            if !op.disturbs.is_empty() {
                op.disturbs = by_object.get(&op.object).cloned().unwrap_or_default().into_iter().collect();
            }
        }
    }

    Rendered {
        target: req.target.clone(),
        renderer: req.renderer.id().to_string(),
        mode,
        why_not: Vec::new(),
        loses: Vec::new(),
        objects: w.objects,
        ops,
        reads: reads.into_iter().collect(),
        unrendered: w.unrendered,
        carried: w.carried,
        refusals,
        disabled_co_writers: w.disabled,
        wanted_pod_labels: w.wanted_pod_labels,
        slots_used: w.slots_used.into_iter().collect(),
        written: w.written.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect(),
    }
}

/// Rule 3, across the whole set.
fn cover(resolved: &ResolvedDeployment, assigned: &[BTreeSet<String>], set: &[Request], targets: &mut [Rendered]) {
    if targets.is_empty() {
        return;
    }
    for f in resolved.fields.iter().filter(|f| owed(f)) {
        let owner = assigned.iter().position(|a| a.contains(&f.path));
        let owner_target = owner.map(|i| set[i].target.as_str());
        let read = targets.iter().any(|t| Some(t.target.as_str()) == owner_target && t.reads.contains(&f.path));
        let said = targets.iter().any(|t| {
            t.unrendered.iter().any(|u| matches(&u.path, &f.path))
                || t.carried.iter().any(|c| matches(&c.path, &f.path))
                || t.refusals.iter().any(|r| r.path.as_deref().is_some_and(|p| p == f.path || matches(p, &f.path)))
        });
        if read || said {
            continue;
        }
        let at = owner_target.and_then(|o| targets.iter().position(|t| t.target == o)).unwrap_or(0);
        let t = &mut targets[at];
        if f.is_never() {
            t.refusals.push(Refusal {
                rule: UNRENDERABLE,
                fact: format!(
                    "'{}' may never be left to a target's default, and no target in this set writes it ({} renders in mode {})",
                    f.path,
                    t.target,
                    t.mode.word()
                ),
                wanted: "a target that writes it, or a thin piece of `pact` that carries it".to_string(),
                available: format!("{} does not carry it in mode {}", t.target, t.mode.word()),
                action: format!("Render with a target whose record carries `{}`, or have the site's profile run a piece that carries it.", f.path),
                path: Some(f.path.clone()),
                at: f.at.clone().or_else(|| Some(set.iter().find(|r| r.target == t.target).map(|r| r.record.file.clone()).unwrap_or_default())),
            });
        } else {
            t.unrendered.push(Unrendered {
                path: f.path.clone(),
                why: "no target in this set writes it".to_string(),
            });
        }
    }
}

/// Rule 8: every list in one order.
fn tidy(t: &mut Rendered) {
    let first_phase: BTreeMap<String, Phase> = t.ops.iter().fold(BTreeMap::new(), |mut m, op| {
        let e = m.entry(op.object.clone()).or_insert(op.phase);
        if op.phase < *e {
            *e = op.phase;
        }
        m
    });
    t.objects.sort_by(|a, b| {
        let pa = first_phase.get(&a.id).copied();
        let pb = first_phase.get(&b.id).copied();
        (pa.is_none(), pa, &a.target, &a.kind, &a.name).cmp(&(pb.is_none(), pb, &b.target, &b.kind, &b.name))
    });
    for op in &mut t.ops {
        op.disturbs.sort();
        op.disturbs.dedup();
    }
    t.ops.sort_by(|a, b| (a.phase, &a.object, &a.id).cmp(&(b.phase, &b.object, &b.id)));
    t.ops.dedup_by(|a, b| a.id == b.id);
    t.unrendered.sort();
    t.unrendered.dedup();
    t.carried.sort();
    t.carried.dedup();
    t.refusals.sort_by(|a, b| (a.rule, &a.path, &a.fact).cmp(&(b.rule, &b.path, &b.fact)));
    t.refusals.dedup();
    t.disabled_co_writers.sort();
    t.disabled_co_writers.dedup();
    t.wanted_pod_labels.sort();
    t.wanted_pod_labels.dedup();
    t.loses.sort();
    t.loses.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_names_a_field_and_everything_below_it() {
        assert!(matches("route.*", "route.then.a->b.carries"));
        assert!(matches("pools.*.settings.*", "pools.p.settings.memory.device-fraction"));
        assert!(matches("replicas.**", "replicas.pools.readers.at-least"));
        assert!(matches("**.on-failure", "hand-offs.kv.on-failure"));
        assert!(matches("hand-offs.kv.on-failure", "hand-offs.kv.on-failure"));
        assert!(!matches("hand-offs.kv.on-failure", "hand-offs.kv"));
        assert!(!matches("pools.*.unit", "pools.p.engine"));
        assert!(!matches("route.then", "route.then-ish"));
    }

    #[test]
    fn the_carriers_table_reads() {
        let rows = carriers();
        for piece in Piece::ALL {
            assert!(rows.iter().any(|r| r.piece == piece), "{} has a row", piece.word());
        }
    }
}
