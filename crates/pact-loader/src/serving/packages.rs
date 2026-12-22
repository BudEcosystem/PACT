//! **Packages** of the serving extension (docs/102 §5,
//! §6.2).
//!
//! A package is a partial deployment written with roles in place of pool
//! names, the places it leaves a deployment to fill in, the capabilities each
//! role's engine must list, and the relations between roles that must hold.
//! The merge itself is [`super::resolve`], which runs before the schema and
//! refuses two writers for one field there. This module runs after the
//! schema, over every merged deployment and every package fixture, and holds
//! each `uses:` line to the package it names.
//!
//! # What a deployment that uses a package owes it
//!
//! - **A pin that still names it.** `uses[].digest` is the digest of the
//!   package as it was pinned: everything in `package.yaml` except its
//!   `fixtures:` (a fixture may pin the package it belongs to, which it could
//!   not if the digest covered the fixture). A published `name@version` is
//!   immutable, so a different digest is refused, and a deployment that pins
//!   none is refused too (docs/102 §5.1): an unpinned use would take a
//!   republished version in silence. A package fixture owes no pin.
//! - **Every role bound, and only the package's roles.**
//! - **Every place filled.** Each `fill-in:` path, with its roles bound, is
//!   written — unless its `needed-when:` says it is not needed: `record-lacks:
//!   <section>.<name>` is needed only when the engine of the place's pool does
//!   not list the name; `setting:` with `is:` only when that pool's setting
//!   has that value; `tier-used: <tier>` only when a kept store has a tier of
//!   that name or medium. What is written must be
//!   the sort of value the fill-in's `type:` says.
//! - **Every capability its roles require**, resolved through
//!   [`super::capability::lookup`] for each pool a role is bound to (or, for a
//!   role bound to a work, each pool that runs it).
//! - **Every relation in `must-hold:`**, from the closed set of seven (below).
//!
//! # The seven relation atoms (docs/102 §5.3)
//!
//! Facts are read where they are recorded: `model.<x>` from the model's row
//! (`facts.<x>`, else the row's own field `<x>`), `device.<x>` from the
//! cluster's class of each device the pool asks for, `engine.<x>` from the
//! pool's engine record, `cluster.<x>` from the cluster record, and anything
//! else from the pool itself (`unit.parallel.tp`). A fact nobody recorded
//! fails the relation: what cannot be shown to hold does not hold.
//!
//! | Atom | Holds when |
//! |---|---|
//! | `same: {fact, across}` | the fact reads the same on every pool of those roles |
//! | `within: {roles, level}` | each pool is kept together at that level or a level it contains, and several pools share their devices |
//! | `bounded: {of, to, within}` | the proportion of the two roles' replicas — the deployment's `replicas.ratio` line for them, else their replica bounds — stays inside `within` |
//! | `compatible: {artefact, with}` | the compiled file's `compiled-for` names the role's engine, its build, its platform and its model |
//! | `divides: {axis, fact}` | on every pool of the package that splits by the axis, its size divides the fact |
//! | `at-least: {quantity, from}` | the count at that path is at least the fact |
//! | `listed: {token, in}` | the role's engine lists the capability |
//!
//! # What a package never writes
//!
//! `answers` (derived from the record, docs/101 rule 15), `bound-at` (one
//! source, docs/102 §4.4) and `costs` (a figure with no measurement behind it
//! on the hardware it lands on).
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-package-left-unfilled` | a needed `fill-in:` place is not written, or holds the wrong sort of value |
//! | `serving/a-must-hold-atom-failed` | a relation of `must-hold:` does not hold, or a line states other than one relation |
//! | `serving/a-pinned-package-that-changed` | `uses[].digest` differs from the package's digest |
//! | `serving/a-package-used-twice` | a deployment's `uses:` names one package on two lines |
//! | `serving/a-package-used-without-a-pin` | a deployment's `uses:` line has no `digest:` (a package fixture is checked with its package and owes none) |
//! | `serving/a-package-that-writes-what-is-derived` | a package writes `answers` or `bound-at` |
//! | `serving/a-cost-without-provenance` | a package writes `costs` |
//! | `serving/an-engine-that-cannot` | a role's engine does not list a capability the package requires (a released package's) |
//! | `serving/a-research-package-waits-for-a-token` (note) | a role's engine does not list a capability a research package requires: what its gate waits for ([`super::research`]) |
//! | `serving/a-name-for-nothing` | a `uses:` line names a version the catalogue lacks, binds a role the package lacks, or leaves one unbound; a package names a role it lacks |
//!
//! A package whose `status:` is `research` checks like any other, but what it
//! requires and no engine lists yet is a note, not a refusal: that is what its
//! gate waits for (docs/102 §5.4 (2), plan D8). That a catalogue row served by
//! it is never bound until the gate lifts is said by [`super::rows`].

use pact_diag::{Diagnostic, Diagnostics, Severity, Span};
use pact_doc::{Map, Node, Value};

use super::capability::{Key, Lookup, lookup_under, reference};
use super::resolve::{Use, bindings, bind_path, find, shown, uses};
use super::{Basis, Catalogue, Merged, at, decide_on, span_of, text_of, words};

const UNFILLED: &str = "serving/a-package-left-unfilled";
const ATOM: &str = "serving/a-must-hold-atom-failed";
const PINNED: &str = "serving/a-pinned-package-that-changed";
const UNPINNED: &str = "serving/a-package-used-without-a-pin";
const TWICE: &str = "serving/a-package-used-twice";
const DERIVED: &str = "serving/a-package-that-writes-what-is-derived";
const COST: &str = "serving/a-cost-without-provenance";
const CANNOT: &str = "serving/an-engine-that-cannot";
const NOTHING: &str = "serving/a-name-for-nothing";
const WAITS: &str = super::research::WAITS;

/// The seven relation atoms, the closed set `must-hold:` is written in.
const ATOMS: [&str; 7] = [
    "same",
    "within",
    "bounded",
    "compatible",
    "divides",
    "at-least",
    "listed",
];

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    for (name, versions) in cat.all_packages().into_iter().flatten() {
        for (version, entry) in versions.node.as_map().into_iter().flatten() {
            package_alone(&format!("{name}@{version}"), &entry.node, diags);
            fill_in_places(cat, &format!("{name}@{version}"), &entry.node, diags);
        }
    }
    for r in resolved {
        deployment(cat, r, diags);
    }
}

/// Each place a package leaves to be filled in is a place of a deployment,
/// under a pool the package names as one of its roles: otherwise every
/// deployment that uses it is told to write a line that cannot be written.
fn fill_in_places(cat: &Catalogue, label: &str, package: &Node, diags: &mut Diagnostics) {
    let roles = words(package.get("roles"));
    for fill in package.get("fill-in").and_then(Node::as_list).into_iter().flatten() {
        let Some(path) = fill.get("path").and_then(text_of) else {
            continue;
        };
        let at = span_of(fill, "path").unwrap_or_else(|| fill.span.clone());
        let segments: Vec<&str> = path.split('.').collect();
        let why = if super::time::place_of(cat.schema, &path).is_none() {
            Some("a deployment has no such place".to_string())
        } else if let ["pools", pool, ..] = segments.as_slice()
            && !roles.iter().any(|r| r == pool)
        {
            Some(format!("'{pool}' is not one of its roles ({})", roles.join(", ")))
        } else {
            None
        };
        let Some(why) = why else { continue };
        diags.push(Diagnostic::error(
            NOTHING,
            at,
            format!(
                "'{label}' leaves '{path}' for a deployment to fill in, and {why}, so no \
                 deployment that uses it can write it."
            ),
            "Name a place of a deployment, under one of the package's roles — \
             `pools.<role>.models`."
                .to_string(),
        ));
    }
}

/// The digest a deployment pins a package by: the package document without
/// its `fixtures:`.
pub fn digest(package: &Node) -> String {
    let mut bare = package.clone();
    if let Some(map) = bare.as_map_mut() {
        map.shift_remove("fixtures");
    }
    pact_doc::digest(&bare)
}

/// Whether the schema already refused something on the line `span` is on, so
/// one mistake draws one message.
fn already_refused(diags: &Diagnostics, span: &Span) -> bool {
    diags.items().iter().any(|d| {
        d.severity == Severity::Error && d.span.file == span.file && d.span.line == span.line
    })
}

// ── the package on its own ──────────────────────────────────────────────────

fn package_alone(label: &str, package: &Node, diags: &mut Diagnostics) {
    let roles = words(package.get("roles"));
    let shape = package.get("shape");

    // answers and bound-at are derived, never written by a package.
    for (_, work) in shape
        .and_then(|s| s.get("work"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .map(|(k, e)| (k, &e.node))
    {
        if let Some(span) = span_of(work, "answers") {
            diags.push(Diagnostic::error(
                DERIVED,
                span,
                format!(
                    "'{label}' writes 'answers'. How exact a work's answers are is worked out \
                     from the engine's record and the pool's settings wherever the package is \
                     used, so a package that wrote it would claim it for hardware it has never \
                     run on."
                ),
                "Remove `answers:` from the package's `shape:`; the checker works it out.",
            ));
        }
    }
    for decided in [package.get("decided"), shape.and_then(|s| s.get("decided"))]
        .into_iter()
        .flatten()
    {
        for (path, entry) in decided.as_map().into_iter().flatten() {
            if let Some(span) = span_of(&entry.node, "bound-at") {
                diags.push(Diagnostic::error(
                    DERIVED,
                    span,
                    format!(
                        "'{label}' writes when '{path}' is fixed ('bound-at'). When a value \
                         may change is read from the specification and the engine's record, \
                         in one place, and a package never says it."
                    ),
                    "Remove `bound-at:` from the package's `decided:` entry.",
                ));
            }
        }
    }

    // costs: anywhere in what the package lays down.
    for part in [shape, package.get("decided")].into_iter().flatten() {
        costs_in(label, part, diags);
    }

    // Roles the package itself names.
    let mut named: Vec<(String, Span, &str)> = Vec::new();
    for (role, entry) in package.get("requires").and_then(Node::as_map).into_iter().flatten() {
        named.push((role.clone(), entry.key_span.clone(), "requires"));
    }
    for between in package
        .get("pays-when")
        .and_then(|p| p.get("between"))
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
    {
        if let Some(role) = text_of(between) {
            named.push((role, between.span.clone(), "pays-when"));
        }
    }
    let freedoms = words(package.get("pays-when").and_then(|p| p.get("freedom")));
    let freedom_known = freedoms.iter().all(|w| {
        matches!(
            w.as_str(),
            "device-class" | "layout" | "batch-size" | "precision"
        )
    });
    if !freedom_known {
        // The schema refuses a freedom it does not know; `between:` is read
        // only beside freedoms it does.
        named.retain(|(_, _, part)| *part != "pays-when");
    }
    for line in package.get("must-hold").and_then(Node::as_list).into_iter().flatten() {
        let written: Vec<&str> = ATOMS.into_iter().filter(|a| line.get(a).is_some()).collect();
        if written.len() != 1 && line.as_map().is_some() {
            diags.push(Diagnostic::error(
                ATOM,
                line.span.clone(),
                format!(
                    "A line of the `must-hold:` of '{label}' states one relation, and this one \
                     states {}.",
                    if written.is_empty() {
                        "none".to_string()
                    } else {
                        written.iter().map(|w| format!("'{w}'")).collect::<Vec<_>>().join(" and ")
                    }
                ),
                "Write each relation on its own line — `- same: {fact: model.fingerprint, across: [readers, writers]}`.",
            ));
            continue;
        }
        for (atom, field) in [
            ("same", "across"),
            ("within", "roles"),
            ("bounded", "of"),
            ("bounded", "to"),
            ("compatible", "with"),
            ("listed", "in"),
        ] {
            let Some(node) = line.get(atom).and_then(|a| a.get(field)) else {
                continue;
            };
            let items: Vec<&Node> = match &node.value {
                Value::List(items) => items.iter().collect(),
                _ => vec![node],
            };
            for item in items {
                if let Some(role) = text_of(item) {
                    named.push((role, item.span.clone(), "must-hold"));
                }
            }
        }
    }
    for (role, span, part) in named {
        if !roles.contains(&role) && !already_refused(diags, &span) {
            diags.push(Diagnostic::error(
                NOTHING,
                span,
                format!(
                    "The `{part}:` of '{label}' names the role '{role}', and the package's roles are {}.",
                    listing(&roles)
                ),
                format!(
                    "Name one of the package's roles, or add `{role}` to its `roles:` list."
                ),
            ));
        }
    }
}

fn costs_in(label: &str, node: &Node, diags: &mut Diagnostics) {
    match &node.value {
        Value::Map(map) => {
            for (key, entry) in map {
                if key == "costs" {
                    diags.push(Diagnostic::error(
                        COST,
                        entry.key_span.clone(),
                        format!(
                            "'{label}' writes what a change costs. A package is used on hardware \
                             it was never measured on, so a figure in it has no measurement \
                             behind it; what a change costs is read from the engine's record, \
                             where each figure says where it came from."
                        ),
                        "Remove `costs:` from the package, and record the figure on the engine's \
                         record token with its `source:`.",
                    ));
                } else {
                    costs_in(label, &entry.node, diags);
                }
            }
        }
        Value::List(items) => {
            for item in items {
                costs_in(label, item, diags);
            }
        }
        _ => {}
    }
}

fn listing(words: &[String]) -> String {
    if words.is_empty() {
        return "none".to_string();
    }
    words.iter().map(|w| format!("'{w}'")).collect::<Vec<_>>().join(", ")
}

// ── one deployment's uses ───────────────────────────────────────────────────

/// One `uses:` line read against one merged deployment.
struct Bound<'a, 'c> {
    cat: &'a Catalogue<'c>,
    r: &'a Merged,
    u: &'a Use<'a>,
    label: String,
}

fn deployment(cat: &Catalogue, r: &Merged, diags: &mut Diagnostics) {
    let Some(lines) = r.node.get("uses").and_then(Node::as_list) else {
        return;
    };
    let packages = cat.root.get("packages");
    // One package, used once: a second line binds its roles again and lays
    // its shape down twice.
    let mut seen: Vec<String> = Vec::new();
    for line in lines {
        let Some(name) = line.get("package").and_then(text_of) else {
            continue;
        };
        if seen.contains(&name) {
            diags.push(Diagnostic::error(
                TWICE,
                line.span.clone(),
                format!(
                    "This deployment uses '{name}' twice. A package is used once; its roles are \
                     bound once, to every pool each stands for."
                ),
                format!(
                    "Keep one `uses:` line for '{name}', and bind a role to several pools there \
                     if it stands for them — `roles: {{target: [readers, writers]}}`."
                ),
            ));
        } else {
            seen.push(name);
        }
    }
    // Names the schema could not check: a version, and the roles.
    for line in lines {
        let (Some(name), Some(version)) = (
            line.get("package").and_then(text_of),
            line.get("version").and_then(text_of),
        ) else {
            continue;
        };
        if cat.all_packages().and_then(|p| p.get(&name)).is_none() {
            continue; // `names: packages` has said so.
        }
        if cat.packages(&name, &version).is_none() {
            let span = span_of(line, "version").unwrap_or_else(|| line.span.clone());
            let held: Vec<String> = cat
                .all_packages()
                .and_then(|p| p.get(&name))
                .and_then(|e| e.node.as_map())
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            diags.push(Diagnostic::error(
                NOTHING,
                span,
                format!(
                    "This deployment uses version '{version}' of '{name}', and the catalogue \
                     holds {} of it.",
                    if held.is_empty() {
                        "no version".to_string()
                    } else {
                        format!("only {}", listing(&held))
                    }
                ),
                format!(
                    "Pin a version the catalogue holds, or publish `packages/{name}/{version}/package.yaml`."
                ),
            ));
        }
    }
    let used = uses(&r.node, packages);
    for u in &used {
        let b = Bound {
            cat,
            r,
            u,
            label: u.label(),
        };
        b.pin(diags);
        if !b.roles_named(diags) {
            continue;
        }
        b.fill_ins(diags);
        b.requires(diags);
        b.must_hold(diags);
    }
}

impl Bound<'_, '_> {
    fn pools(&self) -> Option<&Map> {
        self.r.node.get("pools").and_then(Node::as_map)
    }

    fn pool(&self, name: &str) -> Option<&Node> {
        self.pools()?.get(name).map(|e| &e.node)
    }

    /// The pools a role stands for: the pools it is bound to, and for a work
    /// it is bound to, every pool that runs that work.
    fn pools_of(&self, role: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in self.u.roles.get(role).into_iter().flatten() {
            if self.pool(name).is_some() {
                out.push(name.clone());
            } else {
                for (pool, e) in self.pools().into_iter().flatten() {
                    if words(e.node.get("runs")).contains(name) {
                        out.push(pool.clone());
                    }
                }
            }
        }
        out.dedup();
        out
    }

    /// Every pool any of the package's roles stands for.
    fn all_pools(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for role in words(self.u.package.get("roles")) {
            for p in self.pools_of(&role) {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }

    fn engine_of(&self, pool: &str) -> Option<String> {
        self.pool(pool)?.get("engine").and_then(text_of)
    }

    /// Whether the package used is `status: research` (docs/102 §5.4 (2)).
    fn is_research(&self) -> bool {
        self.u.package.get("status").and_then(text_of).as_deref().is_some_and(super::research::never_bound)
    }

    /// Where a refusal about this `uses:` line points.
    fn line_span(&self) -> Span {
        self.u.line.span.clone()
    }

    fn pin(&self, diags: &mut Diagnostics) {
        let now = digest(self.u.package);
        let Some(pinned) = self.u.line.get("digest").and_then(text_of) else {
            // A fixture is checked with the package it sits in, so it cannot
            // drift from it: only a deployment owes a pin.
            if !self.r.is_fixture {
                diags.push(Diagnostic::error(
                    UNPINNED,
                    self.line_span(),
                    format!(
                        "This deployment uses '{}' with no `digest:`. A deployment pins a \
                         package by digest, as a workspace pins a bundle, so a version \
                         published again with other contents is caught here rather than \
                         checked as if it were what you chose.",
                        self.label
                    ),
                    format!("Add `digest: \"{now}\"` to this `uses:` line."),
                ));
            }
            return;
        };
        if pinned != now {
            diags.push(Diagnostic::error(
                PINNED,
                span_of(self.u.line, "digest").unwrap_or_else(|| self.line_span()),
                format!(
                    "This deployment pinned '{}' at digest '{pinned}', and '{}' as published \
                     now has digest '{now}'. A published version never changes: what this \
                     deployment was checked against is not what the catalogue holds.",
                    self.label, self.label
                ),
                format!(
                    "Publish the changed package as a new version and pin that, or restore \
                     version {} to what was pinned. If the change is the one you meant, pin \
                     `digest: \"{now}\"`.",
                    self.u.version
                ),
            ));
        }
    }

    /// Every role bound, and only the package's roles. `false` when a role is
    /// left unbound, so nothing below reads a role that names nothing.
    fn roles_named(&self, diags: &mut Diagnostics) -> bool {
        let roles = words(self.u.package.get("roles"));
        let bound = bindings(self.u.line);
        let at = span_of(self.u.line, "roles").unwrap_or_else(|| self.line_span());
        let mut whole = true;
        for (role, names) in &bound {
            if !roles.contains(role) {
                diags.push(Diagnostic::error(
                    NOTHING,
                    span_of(self.u.line, &format!("roles.{role}")).unwrap_or_else(|| at.clone()),
                    format!(
                        "This deployment binds the role '{role}' of '{}', and the package's \
                         roles are {}.",
                        self.label,
                        listing(&roles)
                    ),
                    "Bind only the package's roles, each to the pools (or the work) of this \
                     deployment that play it.",
                ));
            } else if names.is_empty() {
                whole = false;
            }
        }
        for role in &roles {
            if bound.get(role).is_none_or(Vec::is_empty) {
                whole = false;
                diags.push(Diagnostic::error(
                    NOTHING,
                    at.clone(),
                    format!(
                        "'{}' has the role '{role}', and this deployment binds it to nothing, \
                         so the package's lines for '{role}' would name a pool nobody wrote.",
                        self.label
                    ),
                    format!("Bind it under `roles:` — `{role}: <a pool of this deployment>`."),
                ));
            }
        }
        whole
    }

    /// Whether the engine of `pool`, under the pool's own key, lists
    /// `<section>.<name>`.
    fn listing(&self, pool: &str, token: &str) -> Listing {
        let Some(node) = self.pool(pool) else {
            return Listing::NoRecord;
        };
        let (section, name) = split(self.cat, token);
        listed(self.cat, &Key::of_pool(node), &section, &name)
    }

    // ── fill-in ─────────────────────────────────────────────────────────────

    fn fill_ins(&self, diags: &mut Diagnostics) {
        for fill in self
            .u
            .package
            .get("fill-in")
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
        {
            let (Some(path), Some(ty)) = (
                fill.get("path").and_then(text_of),
                fill.get("type").and_then(text_of),
            ) else {
                continue;
            };
            // A place that is no place, or under a pool that is no role, is
            // the package's mistake, said once at the package.
            let roles = words(self.u.package.get("roles"));
            let segments: Vec<&str> = path.split('.').collect();
            if super::time::place_of(self.cat.schema, &path).is_none()
                || matches!(segments.as_slice(), ["pools", pool, ..] if !roles.iter().any(|r| r == pool))
            {
                continue;
            }
            for place in bind_path(&path, &self.u.roles) {
                let segments: Vec<&str> = place.split('.').collect();
                let pools = if segments.first() == Some(&"pools") && segments.len() > 1 {
                    vec![segments[1].to_string()]
                } else {
                    self.all_pools()
                };
                if !self.needed(fill.get("needed-when"), &pools) {
                    continue;
                }
                match find(self.cat.schema, &self.r.node, &place)
                    .filter(|n| !matches!(n.value, Value::Null))
                {
                    None => diags.push(
                        Diagnostic::error(
                            UNFILLED,
                            self.line_span(),
                            format!(
                                "'{}' leaves '{place}' for this deployment to fill in ({}), and \
                                 nothing is written there.",
                                self.label,
                                sort_of(&ty)
                            ),
                            format!("Write `{place}` in this deployment — {}.", self.example_of(&ty, &place)),
                        )
                        .with_related(fill.span.clone(), "the package asks for it here"),
                    ),
                    Some(value) => {
                        if let Err(wrong) = self.holds_type(&ty, value)
                            && !already_refused(diags, &value.span)
                        {
                            diags.push(
                                Diagnostic::error(
                                    UNFILLED,
                                    value.span.clone(),
                                    format!(
                                        "'{}' leaves '{place}' to be filled with {}, and {wrong}.",
                                        self.label,
                                        sort_of(&ty)
                                    ),
                                    format!("Write {} there — {}.", sort_of(&ty), self.example_of(&ty, &place)),
                                )
                                .with_related(fill.span.clone(), "the package asks for it here"),
                            );
                        }
                    }
                }
            }
        }
    }

    /// An example of what to write at `place`, from this catalogue's own
    /// names and in the shape the place takes: a list where the place is a
    /// list, one name where it is one.
    fn example_of(&self, ty: &str, place: &str) -> String {
        let first = |m: Option<&Map>| m.and_then(|m| m.keys().next().cloned());
        let is_list = super::time::place_of(self.cat.schema, place)
            .filter(|p| p.setting.is_none())
            .and_then(|p| {
                let (group, field) = p.field.split_once('.')?;
                self.cat.schema.group(group)?.fields.iter().find(|f| f.name == field).map(|f| matches!(f.ty, pact_schema::Ty::ListOf(_)))
            })
            .unwrap_or(false);
        let name = match ty {
            "model-name" => first(self.cat.models()),
            "engine-name" => first(self.cat.engines()),
            "store-name" => first(self.cat.subject("stores")),
            "artefact-name" => first(self.cat.subject("artefacts")),
            "device-request" => {
                let class = self
                    .r
                    .node
                    .get("cluster")
                    .and_then(text_of)
                    .and_then(|c| self.cat.cluster(&c))
                    .and_then(|c| c.get("devices"))
                    .and_then(Node::as_map)
                    .and_then(|m| m.keys().next().cloned())
                    .unwrap_or_else(|| "<class>".to_string());
                return format!("`[{{class: {class}}}]`");
            }
            _ => return example_of(ty).to_string(),
        };
        let name = name.unwrap_or_else(|| format!("<{}>", ty.trim_end_matches("-name")));
        if is_list {
            format!("`[{name}]`")
        } else {
            format!("`{name}`")
        }
    }

    /// Whether a place is needed, by its `needed-when:`.
    fn needed(&self, when: Option<&Node>, pools: &[String]) -> bool {
        let Some(when) = when else {
            return true;
        };
        let mut needed = true;
        if let Some(token) = when.get("record-lacks").and_then(text_of) {
            needed &= pools.is_empty()
                || pools
                    .iter()
                    .any(|p| self.listing(p, &token) != Listing::Listed);
        }
        if let (Some(setting), Some(is)) = (
            when.get("setting").and_then(text_of),
            when.get("is").and_then(text_of),
        ) {
            needed &= pools.iter().any(|p| {
                self.pool(p)
                    .and_then(|n| n.get("settings"))
                    .and_then(Node::as_map)
                    .and_then(|s| s.get(setting.as_str()))
                    .and_then(|e| text_of(&e.node))
                    .is_some_and(|v| v == is)
            });
        }
        if let Some(tier) = when.get("tier-used").and_then(text_of) {
            needed &= self.tier_used(&tier);
        }
        needed
    }

    /// A kept store has a tier of that name, or of that medium.
    fn tier_used(&self, tier: &str) -> bool {
        let keeps = self.r.node.get("keeps").and_then(Node::as_map);
        keeps.into_iter().flatten().any(|(_, kept)| {
            kept.node
                .get("tiers")
                .and_then(Node::as_map)
                .into_iter()
                .flatten()
                .any(|(name, t)| {
                    name == tier || t.node.get("medium").and_then(text_of).as_deref() == Some(tier)
                })
        })
    }

    /// Whether a value is the sort a fill-in's `type:` says; `Err` says what
    /// it is instead.
    fn holds_type(&self, ty: &str, value: &Node) -> Result<(), String> {
        let text = text_of(value);
        match ty {
            "model-name" => {
                let names = words(Some(value));
                if names.is_empty() {
                    return Err("nothing is named there".into());
                }
                match names.iter().find(|m| self.cat.model(m).is_none()) {
                    Some(m) => Err(format!("no row of this catalogue is called '{m}'")),
                    None => Ok(()),
                }
            }
            "engine-name" => match text {
                Some(e) if self.cat.engine(&e).is_some() => Ok(()),
                Some(e) => Err(format!("no engine record of this catalogue is called '{e}'")),
                None => Err(format!("{} is not an engine's name", shown(value))),
            },
            "device-request" => {
                let requests: Vec<&Node> = match &value.value {
                    Value::List(items) => items.iter().collect(),
                    Value::Map(_) => vec![value],
                    _ => Vec::new(),
                };
                if requests.is_empty() || requests.iter().any(|r| r.as_map().is_none()) {
                    Err(format!("{} asks for no device", shown(value)))
                } else {
                    Ok(())
                }
            }
            "count" => match count(value) {
                Some(n) if n >= 1 => Ok(()),
                _ => Err(format!("{} is not a whole number of at least 1", shown(value))),
            },
            "count-range" => {
                let low = value.get("at-least").and_then(count);
                let high = value.get("at-most").and_then(count);
                match (low, high) {
                    (None, None) => Err(format!("{} gives neither `at-least:` nor `at-most:`", shown(value))),
                    (Some(l), Some(h)) if l > h => Err(format!("its `at-least:` ({l}) is above its `at-most:` ({h})")),
                    _ => Ok(()),
                }
            }
            "count-list" => {
                let items: Vec<String> = match &value.value {
                    Value::List(items) => items.iter().filter_map(text_of).collect(),
                    _ => text
                        .unwrap_or_default()
                        .trim_matches(|c| c == '[' || c == ']')
                        .split([',', ' '])
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                };
                if items.is_empty() {
                    return Err(format!("{} lists no count", shown(value)));
                }
                match items.iter().find(|i| i.parse::<u64>().map_or(true, |n| n == 0)) {
                    Some(bad) => Err(format!("'{bad}' is not a whole number of at least 1")),
                    None => Ok(()),
                }
            }
            "setting-value" => match text {
                Some(t) if !t.is_empty() => Ok(()),
                _ => Err(format!("{} is not one value", shown(value))),
            },
            "artefact-name" => self.record_named("artefacts", value),
            "store-name" => self.record_named("stores", value),
            "bytes" => match text.as_deref().and_then(crate::hardware::bytes) {
                Some(_) => Ok(()),
                None => Err(format!("{} is not an amount of memory", shown(value))),
            },
            "parallel-layout" => match value.as_map() {
                Some(m) if !m.is_empty() && m.values().all(|e| count(&e.node).is_some_and(|n| n >= 1)) => Ok(()),
                _ => Err(format!("{} is not a way of splitting, each part a whole number of at least 1", shown(value))),
            },
            _ => Ok(()),
        }
    }

    fn record_named(&self, subject: &str, value: &Node) -> Result<(), String> {
        match text_of(value) {
            Some(n) if self.cat.records(subject, &n).is_some() => Ok(()),
            Some(n) => Err(format!("nothing under `records/{subject}/` is called '{n}'")),
            None => Err(format!("{} is not a name", shown(value))),
        }
    }

    // ── requires ────────────────────────────────────────────────────────────

    fn requires(&self, diags: &mut Diagnostics) {
        for (role, entry) in self
            .u
            .package
            .get("requires")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            for token in words(Some(&entry.node)) {
                for pool in self.pools_of(role) {
                    let Some(engine) = self.engine_of(&pool) else {
                        continue;
                    };
                    let (section, name) = split(self.cat, &token);
                    let said = diags.items().iter().any(|d| {
                        d.rule == CANNOT
                            && d.message.contains(&format!("'{pool}'"))
                            && d.message.contains(&format!("'{name}'"))
                    });
                    if !said && self.listing(&pool, &token) == Listing::NotListed {
                        let basis = self.cat.engine(&engine).map_or(Basis::Exact, Basis::of_record);
                        let at = span_of(self.u.line, &format!("roles.{role}"))
                            .unwrap_or_else(|| self.line_span());
                        // A research package requires what no engine offers
                        // yet: that is what it waits for, not a mistake
                        // (docs/102 §5.4 (2), D8).
                        // A package's fixture illustrates its shape: what the
                        // package waits for is said where a deployment uses it.
                        if self.is_research() && self.r.is_fixture {
                            continue;
                        }
                        if self.is_research() {
                            diags.push(
                                Diagnostic::note(
                                    WAITS,
                                    at,
                                    format!(
                                        "'{pool}' plays '{role}' of the research package '{}', which waits for its \
                                         engine, or a plugin installed into it, to list '{token}', and the record of \
                                         '{engine}' does not. Until one does, a deployment that uses it is checked and \
                                         never bound.",
                                        self.label
                                    ),
                                    format!(
                                        "Nothing needs changing to keep it checked. To bind it, the record of '{engine}', \
                                         or a plugin installed into it (`records/engine-plugins/`), lists `{name}` under \
                                         `{section}:` at `stable` or `plugin` exposure, with its `source:`."
                                    ),
                                )
                                .with_related(entry.key_span.clone(), "the package requires it here"),
                            );
                            continue;
                        }
                        diags.push(decide_on(
                            basis,
                            Diagnostic::error(
                                CANNOT,
                                at,
                                format!(
                                    "'{pool}' plays '{role}' of '{}', which needs its engine to \
                                     list '{token}', and the record of '{engine}' does not.",
                                    self.label
                                ),
                                format!(
                                    "Bind '{role}' to a pool whose engine lists it, or add \
                                     `{name}` under `{section}:` in the record of '{engine}' \
                                     (or of a plugin installed into it), with its `source:`."
                                ),
                            )
                            .with_related(entry.key_span.clone(), "the package requires it here"),
                        ));
                    }
                }
            }
        }
    }

    // ── must-hold ───────────────────────────────────────────────────────────

    fn must_hold(&self, diags: &mut Diagnostics) {
        for line in self
            .u
            .package
            .get("must-hold")
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
        {
            let written: Vec<&str> = ATOMS.into_iter().filter(|a| line.get(a).is_some()).collect();
            let [atom] = written[..] else {
                continue; // said once, on the package itself
            };
            let Some(args) = line.get(atom) else {
                continue;
            };
            let outcome = match atom {
                "same" => self.same(args),
                "within" => self.within(args),
                "bounded" => self.bounded(args),
                "compatible" => self.compatible(args),
                "divides" => self.divides(args),
                "at-least" => self.at_least(args),
                "listed" => self.listed(args),
                _ => Ok(()),
            };
            if let Err(Some((why, basis))) = outcome {
                diags.push(decide_on(
                    basis,
                    Diagnostic::error(
                        ATOM,
                        self.line_span(),
                        format!(
                            "'{}' must hold '{atom}', and on this deployment it does not: {why}.",
                            self.label
                        ),
                        fix_for(atom),
                    )
                    .with_related(line.span.clone(), format!("'{}' states it here", self.label)),
                ));
            }
        }
    }

    fn role_list(&self, node: Option<&Node>) -> Vec<String> {
        let mut out = Vec::new();
        for role in words(node) {
            for p in self.pools_of(&role) {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }

    /// A fact as recorded for one pool: one reading per model, device class
    /// or record it is read from.
    fn fact(&self, pool: &str, fact: &str) -> Result<Vec<(String, String)>, String> {
        if fact.parse::<f64>().is_ok() {
            return Ok(vec![("as written".into(), fact.to_string())]);
        }
        let node = self.pool(pool).ok_or_else(|| format!("there is no pool '{pool}'"))?;
        let (head, rest) = fact.split_once('.').unwrap_or((fact, ""));
        let read = |n: &Node| {
            at(n, &format!("facts.{rest}"))
                .or_else(|| at(n, rest))
                .and_then(text_of)
        };
        match head {
            "model" => {
                let models = words(node.get("models"));
                if models.is_empty() {
                    return Err(format!("'{pool}' names no model to read '{fact}' from"));
                }
                models
                    .iter()
                    .map(|m| {
                        let row = self
                            .cat
                            .model(m)
                            // No row: `names: models` or the fill-in has said so.
                            .ok_or_else(String::new)?;
                        read(row)
                            .map(|v| (format!("'{m}' on '{pool}'"), v))
                            .ok_or_else(|| format!("the row of '{m}' records no '{rest}'"))
                    })
                    .collect()
            }
            "engine" => {
                let engine = self
                    .engine_of(pool)
                    .ok_or_else(|| format!("'{pool}' names no engine to read '{fact}' from"))?;
                let record = self
                    .cat
                    .engine(&engine)
                    .ok_or_else(|| format!("'{engine}' has no record"))?;
                read(record)
                    .map(|v| vec![(format!("'{engine}' on '{pool}'"), v)])
                    .ok_or_else(|| format!("the record of '{engine}' says nothing of '{rest}'"))
            }
            "device" => {
                let cluster = self.cluster()?;
                let classes: Vec<String> = node
                    .get("runs-on")
                    .and_then(|r| r.get("devices"))
                    .and_then(Node::as_list)
                    .into_iter()
                    .flatten()
                    .filter_map(|d| d.get("class").and_then(text_of))
                    .collect();
                if classes.is_empty() {
                    return Err(format!("'{pool}' asks for no class of device to read '{fact}' from"));
                }
                classes
                    .iter()
                    .map(|c| {
                        let device = cluster
                            .get("devices")
                            .and_then(|d| d.get(c))
                            .ok_or_else(|| format!("the cluster has no device class '{c}'"))?;
                        read(device)
                            .map(|v| (format!("'{c}' on '{pool}'"), v))
                            .ok_or_else(|| format!("the device class '{c}' records no '{rest}'"))
                    })
                    .collect()
            }
            "cluster" => {
                let cluster = self.cluster()?;
                read(cluster)
                    .map(|v| vec![("the cluster".to_string(), v)])
                    .ok_or_else(|| format!("the cluster records no '{rest}'"))
            }
            _ => at(node, fact)
                .and_then(text_of)
                .map(|v| vec![(format!("'{pool}'"), v)])
                .ok_or_else(|| format!("'{pool}' writes no '{fact}'")),
        }
    }

    fn cluster(&self) -> Result<&Node, String> {
        let name = self
            .r
            .node
            .get("cluster")
            .and_then(text_of)
            .ok_or("the deployment names no cluster")?;
        self.cat
            .cluster(&name)
            .ok_or_else(|| format!("there is no cluster '{name}'"))
    }

    fn same(&self, args: &Node) -> Outcome {
        let fact = args.get("fact").and_then(text_of).unwrap_or_default();
        let mut seen: Vec<(String, String)> = Vec::new();
        for pool in self.role_list(args.get("across")) {
            seen.extend(self.fact(&pool, &fact).map_err(plain)?);
        }
        let first = seen.first().map(|(_, v)| v.clone());
        if seen.iter().any(|(_, v)| Some(v) != first.as_ref()) {
            return Err(plain(format!(
                "'{fact}' reads {}",
                seen.iter()
                    .map(|(w, v)| format!("'{v}' for {w}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        Ok(())
    }

    fn within(&self, args: &Node) -> Outcome {
        let level = args.get("level").and_then(text_of).unwrap_or_default();
        let cluster = self.cluster().map_err(plain)?;
        let levels = cluster.get("levels").and_then(Node::as_map);
        if levels.and_then(|l| l.get(level.as_str())).is_none() {
            return Err(plain(format!(
                "the cluster has no level '{level}'; its levels are {}",
                listing(&levels.map(|l| l.keys().cloned().collect::<Vec<_>>()).unwrap_or_default())
            )));
        }
        let inside = contained(levels, &level);
        let pools = self.role_list(args.get("roles"));
        for pool in &pools {
            let kept = self
                .pool(pool)
                .and_then(|p| at(p, "runs-on.keep-together.level"))
                .and_then(text_of);
            match kept {
                Some(k) if inside.contains(&k) => {}
                Some(k) => {
                    return Err(plain(format!(
                        "'{pool}' is kept together at '{k}', which is not '{level}' nor a level \
                         one '{level}' contains"
                    )));
                }
                None => {
                    return Err(plain(format!(
                        "'{pool}' says nothing of keeping its devices together, so nothing \
                         keeps it inside one '{level}'"
                    )));
                }
            }
        }
        for pair in pools.windows(2) {
            let shares = |a: &str, b: &str| {
                self.pool(a)
                    .and_then(|p| at(p, "runs-on.shares-devices-with"))
                    .is_some_and(|n| words(Some(n)).iter().any(|w| w == b))
            };
            if !shares(&pair[0], &pair[1]) && !shares(&pair[1], &pair[0]) {
                return Err(plain(format!(
                    "'{}' and '{}' are each kept inside a '{level}', and nothing puts them in \
                     the same one",
                    pair[0], pair[1]
                )));
            }
        }
        Ok(())
    }

    fn bounded(&self, args: &Node) -> Outcome {
        let within: Vec<f64> = args
            .get("within")
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
            .filter_map(number)
            .collect();
        let [low, high] = within[..] else {
            return Err(plain("its `within:` is not two numbers".to_string()));
        };
        let of = self.role_list(args.get("of"));
        let to = self.role_list(args.get("to"));
        let replicas = self.r.node.get("replicas");
        let declared = replicas
            .and_then(|r| r.get("ratio"))
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
            .find(|line| {
                line.get("of").and_then(text_of).is_some_and(|p| of.contains(&p))
                    && line.get("to").and_then(text_of).is_some_and(|p| to.contains(&p))
            });
        let (from, upto, said) = match declared {
            Some(line) => (
                line.get("at-least").and_then(number).unwrap_or(0.0),
                line.get("at-most").and_then(number).unwrap_or(f64::INFINITY),
                "its `replicas.ratio` line".to_string(),
            ),
            None => {
                let bounds = |pools: &[String]| -> Result<(f64, f64), String> {
                    let mut sum = (0.0, 0.0);
                    for p in pools {
                        let b = replicas
                            .and_then(|r| r.get("pools"))
                            .and_then(|r| r.get(p))
                            .ok_or_else(|| format!("nothing bounds how many '{p}' there are"))?;
                        sum.0 += b.get("at-least").and_then(number).unwrap_or(0.0);
                        sum.1 += b.get("at-most").and_then(number).unwrap_or(f64::INFINITY);
                    }
                    Ok(sum)
                };
                let (ol, oh) = bounds(&of).map_err(plain)?;
                let (tl, th) = bounds(&to).map_err(plain)?;
                (
                    if th.is_infinite() { 0.0 } else { ol / th },
                    if tl == 0.0 { f64::INFINITY } else { oh / tl },
                    "their replica bounds".to_string(),
                )
            }
        };
        if from < low || upto > high {
            return Err(plain(format!(
                "{} let the proportion of {} to {} run from {} to {}, outside [{low}, {high}]",
                said,
                listing(&of),
                listing(&to),
                figure(from),
                figure(upto)
            )));
        }
        Ok(())
    }

    fn compatible(&self, args: &Node) -> Outcome {
        let artefact = args.get("artefact").and_then(text_of).unwrap_or_default();
        for pool in self.role_list(args.get("with")) {
            let node = self.pool(&pool).ok_or_else(|| plain(format!("there is no pool '{pool}'")))?;
            let written = at(node, &artefact).and_then(text_of);
            let name = written.clone().unwrap_or_else(|| artefact.clone());
            let Some(record) = self.cat.records("artefacts", &name) else {
                // A name the deployment wrote is held to its fill-in's type.
                return Err(written
                    .is_none()
                    .then(|| (format!("nothing under `records/artefacts/` is called '{name}'"), Basis::Exact)));
            };
            let Some(made) = record.get("compiled-for") else {
                return Err(plain(format!("'{name}' records nothing it was compiled for")));
            };
            let engine = self.engine_of(&pool).unwrap_or_default();
            let engine_record = self.cat.engine(&engine);
            let mut wrong = Vec::new();
            if let Some(e) = made.get("engine").and_then(text_of) {
                let (e_name, e_build) = e.split_once('@').unwrap_or((e.as_str(), ""));
                if e_name != engine {
                    wrong.push(format!("engine '{e_name}' where '{pool}' runs '{engine}'"));
                }
                if !e_build.is_empty() {
                    let build = engine_record.and_then(|r| at(r, "build.version")).and_then(text_of);
                    if build.as_deref() != Some(e_build) {
                        wrong.push(format!("build '{e_build}' where '{engine}' is '{}'", build.unwrap_or_default()));
                    }
                }
            }
            if let Some(v) = made.get("version").and_then(text_of) {
                let build = engine_record.and_then(|r| at(r, "build.version")).and_then(text_of);
                if build.as_deref() != Some(v.as_str()) {
                    wrong.push(format!(
                        "version '{v}' where '{engine}' is '{}'",
                        build.unwrap_or_else(|| "unrecorded".into())
                    ));
                }
            }
            if let Some(p) = made.get("platform").and_then(text_of) {
                let platforms: Vec<String> = engine_record
                    .and_then(|r| r.get("platforms"))
                    .and_then(Node::as_list)
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.get("platform").and_then(text_of))
                    .collect();
                if !platforms.contains(&p) {
                    wrong.push(format!("platform '{p}' where '{engine}' runs on {}", listing(&platforms)));
                }
            }
            if let Some(m) = made.get("model").and_then(text_of) {
                let models = words(node.get("models"));
                if models.iter().any(|m| self.cat.model(m).is_none()) {
                    return Err(None); // a model with no row is refused where it is named
                }
                if !models.contains(&m) {
                    wrong.push(format!("model '{m}' where '{pool}' serves {}", listing(&models)));
                }
            }
            if !wrong.is_empty() {
                return Err(plain(format!("'{name}' was compiled for {}", wrong.join(", and "))));
            }
        }
        Ok(())
    }

    fn divides(&self, args: &Node) -> Outcome {
        let axis = args.get("axis").and_then(text_of).unwrap_or_default();
        let fact = args.get("fact").and_then(text_of).unwrap_or_default();
        for pool in self.all_pools() {
            let Some(size) = self
                .pool(&pool)
                .and_then(|p| at(p, &format!("unit.parallel.{axis}")))
                .and_then(count)
            else {
                continue;
            };
            for (from, value) in self.fact(&pool, &fact).map_err(plain)? {
                let Ok(whole) = value.parse::<u64>() else {
                    return Err(plain(format!("'{fact}' of {from} is '{value}', not a whole number")));
                };
                if size == 0 || whole % size != 0 {
                    return Err(plain(format!(
                        "'{axis}' is {size} on '{pool}', and {size} does not divide '{fact}' of {from} ({whole})"
                    )));
                }
            }
        }
        Ok(())
    }

    fn at_least(&self, args: &Node) -> Outcome {
        let quantity = args.get("quantity").and_then(text_of).unwrap_or_default();
        let from = args.get("from").and_then(text_of).unwrap_or_default();
        let segments: Vec<&str> = quantity.split('.').collect();
        let roles = words(self.u.package.get("roles"));
        // `<role>.<path>` and `pools.<role>.<path>` read the path on each pool
        // the role stands for; any other path is read on the deployment.
        let (pools, rest) = match segments.as_slice() {
            [role, rest @ ..] if roles.iter().any(|r| r == role) => (self.pools_of(role), rest.join(".")),
            ["pools", role, rest @ ..] if roles.iter().any(|r| r == role) => (self.pools_of(role), rest.join(".")),
            _ => (Vec::new(), quantity.clone()),
        };
        let readings: Vec<(String, Option<u64>, Vec<String>)> = if pools.is_empty() {
            let value = find(self.cat.schema, &self.r.node, &rest).and_then(count);
            vec![(format!("'{rest}'"), value, self.all_pools())]
        } else {
            pools
                .iter()
                .map(|p| {
                    let value = self.pool(p).and_then(|n| at(n, &rest)).and_then(count);
                    (format!("'{rest}' on '{p}'"), value, vec![p.clone()])
                })
                .collect()
        };
        for (what, value, context) in readings {
            let Some(value) = value else {
                return Err(plain(format!("{what} is not written as a whole number")));
            };
            let pools = if context.is_empty() { vec![String::new()] } else { context };
            for pool in pools {
                let facts = if from.parse::<f64>().is_ok() {
                    vec![("as written".to_string(), from.clone())]
                } else {
                    self.fact(&pool, &from).map_err(plain)?
                };
                for (source, fact) in facts {
                    let Ok(floor) = fact.parse::<f64>() else {
                        return Err(plain(format!("'{from}' of {source} is '{fact}', not a number")));
                    };
                    if (value as f64) < floor {
                        return Err(plain(format!(
                            "{what} is {value}, below '{from}' of {source} ({fact})"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    fn listed(&self, args: &Node) -> Outcome {
        let token = args.get("token").and_then(text_of).unwrap_or_default();
        for pool in self.role_list(args.get("in")) {
            let Some(engine) = self.engine_of(&pool) else {
                continue;
            };
            if self.listing(&pool, &token) == Listing::NotListed {
                let basis = self.cat.engine(&engine).map_or(Basis::Exact, Basis::of_record);
                return Err(Some((
                    format!("the record of '{engine}', the engine of '{pool}', does not list '{token}'"),
                    basis,
                )));
            }
        }
        Ok(())
    }
}

/// Why a relation does not hold, and the basis of the record that says so;
/// `Err(None)` when it cannot be read because of a mistake already reported.
type Outcome = Result<(), Option<(String, Basis)>>;

/// A reason, as an [`Outcome`]'s error. An empty reason is a mistake said
/// elsewhere, so nothing more is said.
fn plain(why: String) -> Option<(String, Basis)> {
    (!why.is_empty()).then_some((why, Basis::Exact))
}

#[derive(PartialEq, Eq)]
enum Listing {
    Listed,
    NotListed,
    NoRecord,
}

/// Whether an engine lists `<section>.<name>`. A name that runs deeper than
/// one token (`keeps.kv.found-by.prefix`) is the token `kv` with `found-by`
/// holding `prefix`.
fn listed(cat: &Catalogue, key: &Key, section: &str, name: &str) -> Listing {
    match lookup_under(cat, key, section, name) {
        Lookup::Listed(_) => return Listing::Listed,
        Lookup::NoRecord => return Listing::NoRecord,
        Lookup::NotListed => {}
    }
    let Some((token, rest)) = name.split_once('.') else {
        return Listing::NotListed;
    };
    let Lookup::Listed(found) = lookup_under(cat, key, section, token) else {
        return Listing::NotListed;
    };
    let (path, last) = rest.rsplit_once('.').unwrap_or(("", rest));
    let holds = at(found.node, rest).is_some()
        || words(if path.is_empty() { Some(found.node) } else { at(found.node, path) })
            .iter()
            .any(|w| w == last);
    if holds { Listing::Listed } else { Listing::NotListed }
}

/// A capability as `(section, name)`: read the way records read one
/// (`parsers.tool-calls.<name>` has a dotted section), else split at the first
/// dot.
fn split(cat: &Catalogue, token: &str) -> (String, String) {
    reference(cat.schema, token).unwrap_or_else(|| {
        let (section, name) = token.split_once('.').unwrap_or((token, ""));
        (section.to_string(), name.to_string())
    })
}

/// Every level an instance of `level` holds, itself included, through the
/// cluster's `contains:` edges.
fn contained(levels: Option<&Map>, level: &str) -> Vec<String> {
    let mut out = vec![level.to_string()];
    let mut i = 0;
    while i < out.len() {
        let inner = levels
            .and_then(|l| l.get(out[i].as_str()))
            .map(|e| words(e.node.get("contains")))
            .unwrap_or_default();
        for l in inner {
            if !out.contains(&l) {
                out.push(l);
            }
        }
        i += 1;
    }
    out
}

fn count(node: &Node) -> Option<u64> {
    match &node.value {
        Value::Int(i) => u64::try_from(*i).ok(),
        Value::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn number(node: &Node) -> Option<f64> {
    match &node.value {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn figure(n: f64) -> String {
    if n.is_infinite() {
        "no limit".to_string()
    } else {
        format!("{}", (n * 1000.0).round() / 1000.0)
    }
}

/// The sort of value a fill-in `type:` asks for, in words.
fn sort_of(ty: &str) -> &'static str {
    match ty {
        "model-name" => "the name of a model this catalogue has a row for",
        "engine-name" => "the name of an engine this catalogue has a record for",
        "device-request" => "the devices to ask for",
        "count" => "a whole number of at least 1",
        "count-range" => "a range of counts",
        "count-list" => "a list of whole numbers",
        "setting-value" => "one setting's value",
        "artefact-name" => "the name of a compiled file under `records/artefacts/`",
        "store-name" => "the name of a store under `records/stores/`",
        "bytes" => "an amount of memory",
        "parallel-layout" => "a way of splitting a model across devices",
        _ => "a value",
    }
}

fn example_of(ty: &str) -> &'static str {
    match ty {
        "model-name" => "`[chat-model-a]`",
        "engine-name" => "`token-engine`",
        "device-request" => "`[{class: gpu-80g}]`",
        "count" => "`4`",
        "count-range" => "`{at-least: 1, at-most: 8}`",
        "count-list" => "`\"1, 2, 4, 8\"`",
        "setting-value" => "`full`",
        "artefact-name" => "`graphs-for-chat-model-a`",
        "store-name" => "`shared-cache`",
        "bytes" => "`256 GiB`",
        "parallel-layout" => "`{tp: 2}`",
        _ => "the value the package asks for",
    }
}

fn fix_for(atom: &str) -> String {
    match atom {
        "same" => "Bind the roles to pools whose models agree on the fact, or record the fact \
                   on each model's row."
            .into(),
        "within" => "Keep each pool together (`runs-on.keep-together.level`) at the level or a \
                     level inside it, and put pools that must share one with \
                     `runs-on.shares-devices-with`."
            .into(),
        "bounded" => "Write a `replicas.ratio` line for the two pools inside the package's \
                      bounds — `{of: readers, to: writers, at-least: 0.25, at-most: 4}`."
            .into(),
        "compatible" => "Name a compiled file whose `compiled-for` matches the pool's engine, \
                         build, platform and model, or compile one for it."
            .into(),
        "divides" => "Choose a size for the way of splitting that divides the fact — for 256, \
                      `8` or `16` — or record the fact on the row it is read from."
            .into(),
        "at-least" => "Raise the count to at least the fact, or record the fact where it is \
                       read from."
            .into(),
        "listed" => "Bind the role to a pool whose engine lists it, or add it to the engine's \
                     record with its `source:`."
            .into(),
        _ => "Change the deployment so the relation holds.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_contains_what_its_parts_contain() {
        let doc = pact_doc::parse_yaml(
            "node: {contains: []}\nrack: {contains: [node]}\nrow: {contains: [rack]}\n",
            camino::Utf8Path::new("c.yaml"),
        )
        .unwrap();
        let levels = doc.as_map();
        assert_eq!(contained(levels, "row"), ["row", "rack", "node"]);
        assert_eq!(contained(levels, "node"), ["node"]);
    }

    #[test]
    fn a_digest_leaves_the_fixtures_out() {
        let a = pact_doc::parse_yaml("roles: [x]\nfixtures: {one: {cluster: a}}\n", camino::Utf8Path::new("p.yaml")).unwrap();
        let b = pact_doc::parse_yaml("roles: [x]\n", camino::Utf8Path::new("p.yaml")).unwrap();
        assert_eq!(digest(&a), digest(&b));
        let c = pact_doc::parse_yaml("roles: [y]\n", camino::Utf8Path::new("p.yaml")).unwrap();
        assert_ne!(digest(&b), digest(&c));
    }
}
