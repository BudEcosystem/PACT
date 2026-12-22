//! The checks only a resolved deployment can make, run from
//! [`crate::serving::check`] with the other serving rules.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/ports-that-do-not-meet` | V19 (docs/102 §7.4): a route step that crosses two pools hands on a payload one of whose attributes is known on both ends and differs ([`super::ports::meet`]); or hands on an engine's working state (`engine-state: yes`) whose attributes are not known on both ends; or a kept store hands an engine's working state to a pool that cannot be shown to read it as the pool that wrote it ([`super::ports::meet_keep`]). The last two are refused at the receiving pool's line in the deployment's own file |
//! | `serving/a-platform-the-engine-does-not-run-on` | a pool on a device class whose `platform:` the engine's `platforms:` ranges exclude: no range names that platform, or none of those that do admits its version. A line that asks by `needs:` alone, or a pool that asks for no device, is refused only when every class that answers it is excluded |
//! | `serving/an-engine-that-cannot` | a member of a unit (`unit.members.<m>`) the engine lists no `unit-members` token for, under the pool's key |
//! | `serving/a-pool-runs-what-it-cannot` | a member of a unit `runs` a work its pool does not |
//! | `serving/two-names-that-render-as-one` | two pools — of one deployment or of two deployments of the catalogue — or the parts of a pool on two device classes, or a deployment itself, take the same name once made a name a target takes ([`super::ids::dns`]: `<deployment>-<pool>[-<class>]`, lower case, runs of anything but letters and digits made one `-`): rendered, one object would replace the other. Reported at the one that sorts second |
//! | `serving/a-name-with-a-dot-in-it` | a pool, a work, a kept state, one of its tiers, a hand-off, a class of caller or a member of a unit whose name holds a dot: every line below it is known by its dotted path (`pools.<pool>.settings.<name>`), and a dot in the name would read as another path. A setting's name may hold dots; it is the last part of its path |
//!
//! Each refusal that rests on an engine record is decided on that record's
//! basis ([`crate::serving::decide_on`]): a baseline record's arrives as a
//! note.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::Compatible;
use super::ports::{self, TOKENS};
use crate::serving::capability::{self, Version, ranges, read_range, subject_of};
use crate::serving::edges::{self, Family};
use crate::serving::fit::{self, Ask};
use crate::serving::{Basis, Catalogue, Merged, decide_on, span_of, text_of, words};

pub const PORTS: &str = "serving/ports-that-do-not-meet";
pub const PLATFORM: &str = "serving/a-platform-the-engine-does-not-run-on";
const CANNOT: &str = "serving/an-engine-that-cannot";
const RUNS: &str = "serving/a-pool-runs-what-it-cannot";
pub const DOTTED: &str = "serving/a-name-with-a-dot-in-it";
pub const NAMES: &str = "serving/two-names-that-render-as-one";

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

/// Every rule that reads the resolved deployment, over every merged
/// deployment of the catalogue (fixtures included).
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for m in merged {
        ports_meet(cat, m, diags);
        keeps_meet(cat, m, diags);
        platforms(cat, m, diags);
        members(cat, m, diags);
    }
    names(cat, merged, diags);
    dotted(merged, diags);
}

/// The names that are one part of a dotted path hold no dot, each refused
/// once, where it is written.
fn dotted(merged: &[Merged], diags: &mut Diagnostics) {
    let mut seen = BTreeSet::new();
    for m in merged {
        let mut held = |of: Option<&Node>, what: &str| {
            for (name, entry) in of.and_then(Node::as_map).into_iter().flatten().filter(|(n, _)| n.contains('.')) {
                let at = &entry.key_span;
                if !seen.insert((at.file.to_string(), at.line, at.col)) {
                    continue;
                }
                diags.push(Diagnostic::error(
                    DOTTED,
                    at.clone(),
                    format!("{what} called '{name}' has a dot in its name, and what is written under it is known by a path of names joined by dots, so it would read as another line's."),
                    format!("Name it without the dot — `{}` — here and wherever it is named.", name.replace('.', "-")),
                ));
            }
        };
        let d = &m.node;
        held(d.get("work"), "The work");
        held(d.get("pools"), "The pool");
        held(d.get("keeps"), "The kept state");
        held(d.get("hand-offs"), "The hand-off");
        held(d.get("callers"), "The class of caller");
        for (_, pool) in super::fields::entries(d.get("pools")) {
            held(pool.get("unit").and_then(|u| u.get("members")), "The member");
        }
        for (_, keep) in super::fields::entries(d.get("keeps")) {
            held(keep.get("tiers"), "The tier");
        }
    }
}

// ---------------------------------------------------------------------------
// Names a target takes

/// What takes a name in a target's objects: a deployment, one of its pools,
/// or a pool's part on one device class.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Owner {
    deployment: String,
    pool: Option<String>,
    class: Option<String>,
}

impl Owner {
    fn said(&self) -> String {
        match (&self.pool, &self.class) {
            (None, _) => format!("deployment '{}'", self.deployment),
            (Some(p), None) => format!("pool '{p}' of deployment '{}'", self.deployment),
            (Some(p), Some(c)) => format!("the part of pool '{p}' on '{c}' of deployment '{}'", self.deployment),
        }
    }

    fn written(&self) -> String {
        let mut t = self.deployment.clone();
        for x in [&self.pool, &self.class].into_iter().flatten() {
            t.push('-');
            t.push_str(x);
        }
        t
    }
}

/// Every name a target makes of a deployment, its pools and their parts on
/// two device classes, taken twice: refused at the owner that sorts second.
fn names(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let mut taken: std::collections::BTreeMap<String, Vec<(Owner, Span)>> = std::collections::BTreeMap::new();
    for m in merged.iter().filter(|m| !m.is_fixture) {
        let d = &m.node;
        let whole = Owner { deployment: m.name.clone(), pool: None, class: None };
        let at = Span::whole_file(d.span.file.clone());
        let mut owners = vec![(whole, at)];
        let pools = d.get("pools").and_then(Node::as_map);
        for (pool, _) in fit::pools(d) {
            // At the pool's line in the deployment's own file, or at that
            // file when a package wrote the pool.
            let at = pools
                .and_then(|ps| ps.get(pool))
                .map(|e| e.key_span.clone())
                .filter(|s| s.file == d.span.file)
                .unwrap_or_else(|| Span::whole_file(d.span.file.clone()));
            owners.push((Owner { deployment: m.name.clone(), pool: Some(pool.to_string()), class: None }, at.clone()));
            let groups = super::assign::assign(cat, m, pool);
            if groups.len() > 1 {
                for g in groups {
                    owners.push((Owner { deployment: m.name.clone(), pool: Some(pool.to_string()), class: Some(g.class.clone()) }, at.clone()));
                }
            }
        }
        for (o, at) in owners {
            let id = format!("{}#{}", o.deployment, o.written());
            taken.entry(super::ids::dns(&o.written(), &id, 63)).or_default().push((o, at));
        }
    }
    for (name, mut owners) in taken {
        owners.sort_by(|a, b| a.0.cmp(&b.0));
        owners.dedup_by(|a, b| a.0 == b.0);
        let Some((first, _)) = owners.first().cloned() else { continue };
        for (o, at) in owners.iter().skip(1) {
            diags.push(Diagnostic::error(
                NAMES,
                at.clone(),
                format!(
                    "{} takes the name '{name}' in a target's objects and labels, and so does {}: {}, \
                     so rendered, one object would replace the other.",
                    capitalised(&o.said()),
                    first.said(),
                    if o.written() == first.written() {
                        format!("both are '{}' joined by `-`", o.written())
                    } else {
                        format!("'{}' and '{}' differ only in case or in what is not a letter or a digit", o.written(), first.written())
                    }
                ),
                format!(
                    "Rename {} (or {}) so the two differ in letters or digits.",
                    o.said(),
                    first.said()
                ),
            ));
        }
    }
}

fn capitalised(text: &str) -> String {
    let mut c = text.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn basis_of(cat: &Catalogue, engine: &str) -> Basis {
    cat.engine(engine).map_or(Basis::Exact, Basis::of_record)
}

// ---------------------------------------------------------------------------
// V19

fn ports_meet(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let d = &m.node;
    let steps = edges::steps(d);
    let mut said: BTreeSet<(String, String, String, usize, usize)> = BTreeSet::new();
    for e in edges::derive(cat, m).iter().filter(|e| e.family == Family::Cut) {
        let Some((a, b)) = steps
            .iter()
            .find(|(_, _, s)| s.span == e.at)
            .map(|(a, b, _)| (a.clone(), b.clone()))
        else {
            continue;
        };
        if !said.insert((e.from.clone(), e.to.clone(), e.at.file.to_string(), e.at.line, e.at.col)) {
            continue;
        }
        let payload = e.payload.clone().unwrap_or_else(|| TOKENS.to_string());
        let meeting = ports::meet(cat, m, (&e.from, &a), (&e.to, &b), &payload);
        if meeting.compatible == Compatible::Unknown
            && (ports::is_engine_state(cat, m, &e.from, &payload) || ports::is_engine_state(cat, m, &e.to, &payload))
        {
            let engine = |p: &str| text(d.get("pools").and_then(|x| x.get(p)).unwrap_or(d), "engine").unwrap_or_default();
            diags.push(decide_on(
                basis_of(cat, &engine(&e.from)),
                unshown(
                    m,
                    &e.to,
                    format!("The step from '{a}' on '{}' to '{b}' on '{}' hands on", e.from, e.to),
                    &payload,
                    &meeting.unknown,
                    (&engine(&e.from), &engine(&e.to)),
                    format!("or run '{a}' and '{b}' on one pool"),
                ),
            ));
            continue;
        }
        if meeting.compatible != Compatible::No {
            continue;
        }
        let engine = text(d.get("pools").and_then(|p| p.get(&e.from)).unwrap_or(d), "engine").unwrap_or_default();
        let may = if e.strength == edges::Strength::May
            && !edges::does(&edges::derive(cat, m)).any(|x| x.from == e.from && x.to == e.to && x.at == e.at)
        {
            " if a change moved the work there"
        } else {
            ""
        };
        let parts: Vec<String> = meeting
            .differ
            .iter()
            .map(|x| {
                format!(
                    "'{}' is '{}' on '{}' ({}) and '{}' on '{}' ({})",
                    x.attribute, x.sending.value, e.from, x.sending.from, x.receiving.value, e.to, x.receiving.from
                )
            })
            .collect();
        let first = &meeting.differ[0];
        diags.push(decide_on(
            basis_of(cat, &engine),
            Diagnostic::error(
                PORTS,
                e.at.clone(),
                format!(
                    "The step from '{a}' on '{}' to '{b}' on '{}' hands on '{payload}', and the two \
                     ends would not read it the same way{may}: {}.",
                    e.from,
                    e.to,
                    parts.join("; ")
                ),
                format!(
                    "Make '{}' the same on both pools — write `{}` where `{}` is read, or the \
                     other way round — or run '{a}' and '{b}' on one pool.",
                    first.attribute, first.sending.value, first.receiving.from
                ),
            ),
        ));
    }
}

/// Every keep edge that hands an engine's working state to a pool that
/// cannot be shown to read it as the pool that wrote it.
fn keeps_meet(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let d = &m.node;
    let engine = |p: &str| text(d.get("pools").and_then(|x| x.get(p)).unwrap_or(d), "engine").unwrap_or_default();
    let mut said: BTreeSet<(String, String)> = BTreeSet::new();
    for e in edges::derive(cat, m).iter().filter(|e| e.family == Family::Keep) {
        let Some(payload) = e.payload.clone() else { continue };
        if !said.insert((e.from.clone(), e.to.clone())) {
            continue;
        }
        let Some((writer, meeting)) = ports::meet_keep(cat, m, &e.from, &e.to, &payload) else { continue };
        let state = ports::is_engine_state(cat, m, &writer, &payload) || ports::is_engine_state(cat, m, &e.to, &payload);
        if meeting.compatible == Compatible::Yes || !state {
            continue;
        }
        let what = format!("The kept store '{}', written by '{writer}', hands on to '{}'", e.from, e.to);
        let diag = if meeting.compatible == Compatible::No {
            let parts: Vec<String> = meeting
                .differ
                .iter()
                .map(|x| format!("'{}' is '{}' on '{writer}' ({}) and '{}' on '{}' ({})", x.attribute, x.sending.value, x.sending.from, x.receiving.value, e.to, x.receiving.from))
                .collect();
            Diagnostic::error(
                PORTS,
                own_line(m, &e.to),
                format!("{what} '{payload}', and the two would not read it the same way: {}.", parts.join("; ")),
                format!("Make '{}' the same on '{writer}' and '{}', or keep the store for one engine.", meeting.differ[0].attribute, e.to),
            )
        } else {
            unshown(m, &e.to, what, &payload, &meeting.unknown, (&engine(&writer), &engine(&e.to)), "or keep the store for one engine".to_string())
        };
        diags.push(decide_on(basis_of(cat, &engine(&writer)), diag));
    }
}

/// The line of pool `pool` in the deployment's own file, or that file.
fn own_line(m: &Merged, pool: &str) -> Span {
    let d = &m.node;
    d.get("pools")
        .and_then(Node::as_map)
        .and_then(|ps| ps.get(pool))
        .map(|e| e.key_span.clone())
        .filter(|s| s.file == d.span.file)
        .unwrap_or_else(|| Span::whole_file(d.span.file.clone()))
}

/// An engine's working state handed on with attributes not known on both
/// ends: nothing shows the receiver reads it as the sender wrote it.
fn unshown(m: &Merged, to: &str, what: String, payload: &str, unknown: &[String], engines: (&str, &str), other: String) -> Diagnostic {
    let listed: Vec<String> = unknown.iter().map(|a| format!("'{a}'")).collect();
    let engines_said = if engines.0 == engines.1 {
        format!("both run '{}'", engines.0)
    } else {
        format!("one runs '{}' and the other '{}'", engines.0, engines.1)
    };
    Diagnostic::error(
        PORTS,
        own_line(m, to),
        format!(
            "{what} '{payload}', an engine's own working state, which only an engine in the same \
             state can read; and nothing shows the two ends are: {} {} not known on both ends \
             ({engines_said}), and no record names a converter between them.",
            listed.join(", "),
            if listed.len() == 1 { "is" } else { "are" }
        ),
        format!(
            "Write {} the same on both pools (a setting the engines list, or a fact of the model's \
             row) — {other}.",
            listed.join(" and ")
        ),
    )
}

// ---------------------------------------------------------------------------
// Platforms

/// Why a class's platform is not one the engine runs on, or `None` when it
/// is, or the engine says nothing either way.
fn excluded(engine: &Node, platform: &Node) -> Option<String> {
    let all = ranges(engine.get("platforms"));
    if all.is_empty() {
        return None;
    }
    let name = text(platform, "name")?;
    let mine: Vec<&Node> = all
        .iter()
        .copied()
        .filter(|r| subject_of(r) == Some(("platform", name.as_str())))
        .collect();
    let listed = |rs: &[&Node]| -> String {
        rs.iter()
            .filter_map(|r| {
                let (_, p) = subject_of(r)?;
                Some(format!("{p} {}", text(r, "range").unwrap_or_default()))
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    if mine.is_empty() {
        return Some(format!("it lists no range of '{name}' — its platforms are {}", listed(&all)));
    }
    let version = text(platform, "version")?;
    let Some(v) = Version::read(&version) else {
        return None; // a version that does not read is refused where it is written
    };
    let readable: Vec<_> = mine.iter().filter_map(|r| text(r, "range").and_then(|t| read_range(&t))).collect();
    if readable.len() < mine.len() || readable.iter().any(|r| r.admits(&v)) {
        return None; // a range that does not read decides nothing
    }
    Some(format!("its range of '{name}' is {}, which leaves out {version}", listed(&mine)))
}

fn platforms(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let d = &m.node;
    let Some(cluster) = d.get("cluster").and_then(text_of).and_then(|c| cat.cluster(&c)) else {
        return;
    };
    for (pool, p) in fit::pools(d) {
        let Some(engine_name) = text(p, "engine") else { continue };
        let Some(engine) = cat.engine(&engine_name) else { continue };
        let basis = Basis::of_record(engine);
        for Ask { line, classes, .. } in fit::asks(cluster, p) {
            let out: Vec<(&str, String, String)> = classes
                .iter()
                .filter_map(|(name, class)| {
                    let platform = class.get("platform")?;
                    let why = excluded(engine, platform)?;
                    let said = format!(
                        "{}{}",
                        text(platform, "name").unwrap_or_default(),
                        text(platform, "version").map(|v| format!(" {v}")).unwrap_or_default()
                    );
                    Some((*name, said, why))
                })
                .collect();
            let named = line.and_then(|l| text(l, "class"));
            // A line that names its class is refused for it; one answered by
            // `needs:` alone (or no line) only when every class answering it is
            // excluded.
            let refuse: Vec<&(&str, String, String)> =
                if named.is_some() || (!out.is_empty() && out.len() == classes.len()) {
                    out.iter().collect()
                } else {
                    Vec::new()
                };
            for (class, said, why) in refuse {
                let span: Span = match line {
                    Some(l) => span_of(l, "class").unwrap_or_else(|| l.span.clone()),
                    None => span_of(p, "engine").unwrap_or_else(|| p.span.clone()),
                };
                diags.push(decide_on(
                    basis,
                    Diagnostic::error(
                        PLATFORM,
                        span,
                        format!(
                            "Pool '{pool}' runs '{engine_name}' on '{class}', whose platform is \
                             {said}, and the engine does not run there: {why}."
                        ),
                        format!(
                            "Run '{pool}' on a class whose platform engines/{engine_name}.yaml lists \
                             under `platforms:`, or use an engine record whose `platforms:` holds {said}."
                        ),
                    ),
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Members of a unit

fn members(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let d = &m.node;
    for (pool, p) in fit::pools(d) {
        let list = fit::members(p);
        if list.is_empty() {
            continue;
        }
        let engine = text(p, "engine").unwrap_or_default();
        let key = super::tokens::capability_key(cat, m, pool);
        let runs = words(p.get("runs"));
        let map = p.get("unit").and_then(|u| u.get("members")).and_then(Node::as_map);
        for (name, member) in list {
            let span = map
                .and_then(|mm| mm.get(name))
                .map_or_else(|| member.span.clone(), |e| e.key_span.clone());
            if cat.engine(&engine).is_some()
                && key
                    .as_ref()
                    .is_some_and(|k| capability::found_under(cat, k, "unit-members", name).is_none())
            {
                let listed: Vec<String> = key
                    .as_ref()
                    .map(|k| capability::available(cat, k, "unit-members"))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|n| format!("'{n}'"))
                    .collect();
                diags.push(decide_on(
                    basis_of(cat, &engine),
                    Diagnostic::error(
                        CANNOT,
                        span.clone(),
                        format!(
                            "Pool '{pool}' makes its unit of a member '{name}', and engine \
                             '{engine}' lists no member of that kind under `unit-members:`{}.",
                            if listed.is_empty() {
                                String::new()
                            } else {
                                format!(" (it lists {})", listed.join(", "))
                            }
                        ),
                        format!(
                            "Name the member as engines/{engine}.yaml lists it under \
                             `unit-members:`, or add `{name}: {{source: …, cadence: …}}` there with \
                             where it is documented."
                        ),
                    ),
                ));
            }
            for item in member.get("runs").and_then(Node::as_list).unwrap_or_default() {
                let Some(w) = text_of(item) else { continue };
                if runs.contains(&w) {
                    continue;
                }
                diags.push(Diagnostic::error(
                    RUNS,
                    item.span.clone(),
                    format!(
                        "The member '{name}' of pool '{pool}' runs '{w}', and the pool does not: a \
                         member does some of the work its pool runs, never other work."
                    ),
                    format!("Add '{w}' to `runs:` (and `can-run:`) of '{pool}', or take it out of the member's `runs:`."),
                ));
            }
        }
    }
}
