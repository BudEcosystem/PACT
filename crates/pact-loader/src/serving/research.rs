//! **Research packages and engines** (docs/101 §4.8; docs/102 §5.1, §5.4
//! (2), (3), §14 row 6; phases 5-6, plan §0.1 D8, §4.7).
//!
//! A deployment that uses a research package, or runs a pool on a research
//! engine, is checked like any other and is never bound: [`reasons`] says
//! why one is research, [`bindable`] whether nothing keeps it from being
//! bound. `rows.rs` says `serving/a-research-deployment-is-never-bound` on a
//! row such a deployment serves; `pact plan` and the figures' binding read
//! [`bindable`].
//!
//! # The research gate (D8)
//!
//! A research package names, under `requires:`, the capabilities an engine
//! must offer before the arrangement can run. Its **gate lifts** for one
//! deployment when every token its `requires:` lists is listed, under each
//! pool its roles stand for, by that pool's engine or by a plugin installed
//! into it under the capability key (`records/engine-plugins/`), at `stable`
//! or `plugin` exposure ([`LIFTS_AT`]). A token listed only behind a
//! developer flag, as an internal hook or deprecated does not lift it. A
//! package that requires nothing never lifts: nothing an engine lists could
//! show that it runs the arrangement. The package's `status:` stays
//! `research` (a published version never changes); only the deployment
//! becomes bindable. [`waits`] says what one use still waits for.
//!
//! # What a research package's own lines may lack
//!
//! A research package exists because no engine offers it yet, so the
//! capabilities it requires are missing from today's records by design. A
//! capability refusal the package's own lines cause — a token its
//! `requires:` names, written in its own `package.yaml` (a unit member's
//! name, a payload, a change) — is said as a note under the same rule
//! ([`waiting`], the `decide_on` pattern); every other refusal stays what it
//! was. `packages.rs` says an unmet `requires:` token of a research package as
//! the note `serving/a-research-package-waits-for-a-token`, and `records.rs`
//! passes its refusals through [`waiting`]. A unit member's name is refused by
//! the resolved deployment's checks, which run before this file: [`check`]
//! says those again as notes. A package's fixture illustrates its shape and is
//! never bound: what its own lines wait for is not said there at all
//! ([`waiting_in`]), only where a deployment uses the package.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-binding-to-a-research-deployment` (error) | a `bindings/` record binds an agent to a model whose every `served-by` line names a deployment that is not bindable (research, its gate shut) |
//! | `serving/a-research-package-waits-for-a-token` (note, said by `packages.rs`) | a role's engine does not list a token a research package requires |
//!
//! Owner: slice S7 (phases 5-6). The foundation moved `never_bound` and the
//! reasons here from `rows.rs`.

use pact_diag::{Diagnostic, Diagnostics, Severity, Span};
use pact_doc::Node;

use super::capability::{Found, Key, found_under, reference};
use super::resolve::{Use, uses};
use super::{Catalogue, Merged, at, span_of, text_of, words};

/// A binding whose model only research deployments serve.
pub const BOUND_TO_RESEARCH: &str = "serving/a-binding-to-a-research-deployment";
/// An unmet `requires:` token of a research package (a note).
pub const WAITS: &str = "serving/a-research-package-waits-for-a-token";

/// The exposures at which a listed token lifts a research gate.
pub const LIFTS_AT: [&str; 2] = ["stable", "plugin"];

const CANNOT: &str = "serving/an-engine-that-cannot";

/// The research rules over a merged catalogue: a binding to a model only
/// research deployments serve, and the unit members a research package's own
/// lines name, said as notes.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    members_said_as_notes(cat, merged, diags);
    bindings(cat, diags);
}

/// Whether a status keeps what carries it from being bound. The three words
/// are `&status` in `spec/schema.yaml`: an engine's `kind:`, a package's and a
/// rewrite's `status:` (docs/101 §4.8, docs/102 §5.1).
pub fn never_bound(status: &str) -> bool {
    match status.trim() {
        "research" => true,
        // A released build and a service somebody runs are bound like
        // anything else; any other word the schema has refused already.
        "released" | "service" => false,
        _ => false,
    }
}

/// One token a research package's gate waits for, on one pool.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wait {
    pub pool: String,
    /// `<section>.<name>`, as `requires:` writes it.
    pub token: String,
    /// The exposure it is listed at, when it is listed below `stable` and
    /// `plugin`; `None` when nothing lists it.
    pub listed_at: Option<String>,
}

impl Wait {
    fn text(&self) -> String {
        match &self.listed_at {
            Some(e) => format!("'{}' on '{}' (listed only at exposure '{e}')", self.token, self.pool),
            None => format!("'{}' on '{}'", self.token, self.pool),
        }
    }
}

/// What the research package `u` uses still waits for in `deployment`:
/// `None` when its gate has lifted (or it is not research), `Some(waits)`
/// otherwise — empty when nothing could be held to a pool (the package
/// requires nothing, or its roles stand for no pool), so nothing could lift
/// it. Sorted by pool, then token.
fn gate(cat: &Catalogue, deployment: &Node, u: &Use) -> Option<Vec<Wait>> {
    let status = u.package.get("status").and_then(text_of);
    if !status.as_deref().is_some_and(never_bound) {
        return None;
    }
    let mut waits: Vec<Wait> = Vec::new();
    let mut any = false;
    for (role, entry) in u.package.get("requires").and_then(Node::as_map).into_iter().flatten() {
        for token in words(Some(&entry.node)) {
            for pool in pools_of(deployment, u, role) {
                let Some(node) = at(deployment, &format!("pools.{pool}")) else {
                    continue;
                };
                any = true;
                let exposure = found(cat, &Key::of_pool(node), &token)
                    .map(|f| f.token.exposure.unwrap_or("stable").to_string());
                match exposure {
                    Some(e) if LIFTS_AT.contains(&e.as_str()) => {}
                    listed_at => waits.push(Wait { pool, token: token.clone(), listed_at }),
                }
            }
        }
    }
    if any && waits.is_empty() {
        return None;
    }
    waits.sort();
    waits.dedup();
    Some(waits)
}

/// Every research package `deployment` uses whose gate is shut, as
/// `(name@version, what it waits for)`, in the order the uses are written.
pub fn waits(cat: &Catalogue, deployment: &Node) -> Vec<(String, Vec<Wait>)> {
    uses(deployment, cat.root.get("packages"))
        .iter()
        .filter_map(|u| gate(cat, deployment, u).map(|w| (u.label(), w)))
        .collect()
}

/// The pools a role of `u` stands for in `deployment`: the pools it is
/// bound to, and for a work it is bound to, every pool that runs that work.
fn pools_of(deployment: &Node, u: &Use, role: &str) -> Vec<String> {
    let pools = deployment.get("pools").and_then(Node::as_map);
    let mut out: Vec<String> = Vec::new();
    for name in u.roles.get(role).into_iter().flatten() {
        if pools.is_some_and(|m| m.contains_key(name)) {
            out.push(name.clone());
            continue;
        }
        for (pool, e) in pools.into_iter().flatten() {
            if words(e.node.get("runs")).contains(name) {
                out.push(pool.clone());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The capability `token` (`<section>.<name>`) as the key's engine, or a
/// plugin installed into it, lists it. A name that runs deeper than one
/// token (`keeps.kv.found-by.prefix`) is the token `kv` holding `found-by:
/// prefix`, read as `packages.rs` reads a `requires:` line.
fn found<'a>(cat: &Catalogue<'a>, key: &Key, token: &str) -> Option<Found<'a>> {
    let (section, name) = reference(cat.schema, token).unwrap_or_else(|| {
        let (s, n) = token.split_once('.').unwrap_or((token, ""));
        (s.to_string(), n.to_string())
    });
    if let Some(f) = found_under(cat, key, &section, &name) {
        return Some(f);
    }
    let (first, rest) = name.split_once('.')?;
    let f = found_under(cat, key, &section, first)?;
    let (path, last) = rest.rsplit_once('.').unwrap_or(("", rest));
    let holds = at(f.token.node, rest).is_some()
        || words(if path.is_empty() { Some(f.token.node) } else { at(f.token.node, path) })
            .iter()
            .any(|w| w == last);
    holds.then_some(f)
}

/// Why one deployment is research: the packages it uses whose gate is shut
/// and the engines its pools run on whose status says so, in the order
/// written. Empty: nothing keeps it from being bound.
pub fn reasons(cat: &Catalogue, deployment: &Node) -> Vec<String> {
    let mut reasons = Vec::new();
    for (label, waits) in waits(cat, deployment) {
        if waits.is_empty() {
            reasons.push(format!("uses the research package '{label}'"));
        } else {
            let tokens: Vec<String> = waits.iter().map(Wait::text).collect();
            reasons.push(format!(
                "uses the research package '{label}', whose gate waits for {} to be listed at stable or plugin exposure",
                joined(&tokens)
            ));
        }
    }
    for (_, entry) in deployment.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let Some(engine) = entry.node.get("engine").and_then(text_of) else {
            continue;
        };
        let kind = cat.engine(&engine).and_then(|e| e.get("kind")).and_then(text_of);
        if kind.as_deref().is_some_and(never_bound) {
            let reason = format!("runs on the research engine '{engine}'");
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
    }
    reasons
}

fn joined(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Whether the deployment named `deployment` may be bound: it exists and
/// nothing makes it research ([`reasons`] is empty). A name for no
/// deployment is never bindable.
pub fn bindable(cat: &Catalogue, deployment: &str) -> bool {
    cat.deployment(deployment).is_some_and(|d| reasons(cat, d).is_empty())
}

/// The research package written in the file `file` whose `requires:` names
/// `token`, as `name@version` — the package whose own line a refusal of
/// `token` at that file points into.
pub fn requiring(cat: &Catalogue, file: &str, token: &str) -> Option<String> {
    for (name, versions) in cat.all_packages().into_iter().flatten() {
        for (version, entry) in versions.node.as_map().into_iter().flatten() {
            let package = &entry.node;
            if package.span.file.as_str() != file
                || !package.get("status").and_then(text_of).as_deref().is_some_and(never_bound)
            {
                continue;
            }
            let required = package
                .get("requires")
                .and_then(Node::as_map)
                .into_iter()
                .flatten()
                .any(|(_, e)| words(Some(&e.node)).iter().any(|t| t == token));
            if required {
                return Some(format!("{name}@{version}"));
            }
        }
    }
    None
}

/// `d`, a capability refusal of `token` at `span`, as a note when a research
/// package's own line wrote it and requires the token ([`requiring`]); as it
/// was otherwise.
pub fn waiting(cat: &Catalogue, span: &Span, token: &str, mut d: Diagnostic) -> Diagnostic {
    if d.severity != Severity::Error {
        return d;
    }
    let Some(label) = requiring(cat, span.file.as_str(), token) else {
        return d;
    };
    d.severity = Severity::Note;
    d.message = format!(
        "{} The research package '{label}' wrote this line and waits for an engine, or a plugin \
         installed into one, to list '{token}': a deployment that uses it is checked and never \
         bound until one does (reported, not enforced).",
        d.message.trim_end()
    );
    d
}

/// [`waiting`], for a refusal said while checking one merged deployment:
/// `None` — nothing said — for a package fixture (`fixture`) when a research
/// package's own line wrote it. A fixture illustrates its package's shape and
/// is never bound; what a research package waits for is said where a
/// deployment uses it.
pub fn waiting_in(cat: &Catalogue, fixture: bool, span: &Span, token: &str, d: Diagnostic) -> Option<Diagnostic> {
    if fixture && d.severity == Severity::Error && requiring(cat, span.file.as_str(), token).is_some() {
        return None;
    }
    Some(waiting(cat, span, token, d))
}

/// A unit member a research package's own `members:` names and requires,
/// refused by the resolved deployment's checks (which run before this file)
/// because no engine lists it: said again as a note ([`waiting`]), or not at
/// all when only package fixtures name it ([`waiting_in`]). The refusal is
/// found by its rule, its place, and the pool, member and engine it names
/// (`Pool '<p>' makes its unit of a member '<m>', and engine '<e>'`).
fn members_said_as_notes(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    struct Written {
        span: Span,
        token: String,
        said_as: String,
        fixture: bool,
    }
    let mut written: Vec<Written> = Vec::new();
    for m in merged {
        for (pool, p) in m.node.get("pools").and_then(Node::as_map).into_iter().flatten() {
            let engine = p.node.get("engine").and_then(text_of).unwrap_or_default();
            let members = at(&p.node, "unit.members").and_then(Node::as_map);
            for (name, e) in members.into_iter().flatten() {
                written.push(Written {
                    span: e.key_span.clone(),
                    token: format!("unit-members.{name}"),
                    said_as: format!("Pool '{pool}' makes its unit of a member '{name}', and engine '{engine}' "),
                    fixture: m.is_fixture,
                });
            }
        }
    }
    let mut changed = false;
    let mut renewed: Vec<Diagnostic> = Vec::new();
    for d in diags.items() {
        let here: Vec<&Written> = written
            .iter()
            .filter(|w| w.span == d.span && d.message.starts_with(&w.said_as))
            .collect();
        if d.rule != CANNOT || d.severity != Severity::Error || here.is_empty() {
            renewed.push(d.clone());
            continue;
        }
        let fixture = here.iter().all(|w| w.fixture);
        match waiting_in(cat, fixture, &d.span, &here[0].token, d.clone()) {
            Some(n) => {
                changed |= n.severity != d.severity;
                renewed.push(n);
            }
            None => changed = true,
        }
    }
    if changed {
        diags.retain(|_| false);
        diags.extend(renewed);
    }
}

/// `serving/a-binding-to-a-research-deployment`: a binding record binds an
/// agent to a model whose every way of being served is a deployment that is
/// not bindable. A model the catalogue holds no row for, or served by any
/// line that is not such a deployment, is not this rule's.
fn bindings(cat: &Catalogue, diags: &mut Diagnostics) {
    let mut names: Vec<&String> = cat.bindings().into_iter().flatten().map(|(n, _)| n).collect();
    names.sort();
    for name in names {
        let Some(record) = cat.binding(name) else { continue };
        for line in record.get("binds").and_then(Node::as_list).into_iter().flatten() {
            let Some(model) = line.get("model").and_then(text_of) else { continue };
            let Some(row) = cat.model(&model) else { continue };
            let served: Vec<&Node> = row.get("served-by").and_then(Node::as_list).unwrap_or_default().iter().collect();
            let mut research: Vec<(String, Vec<String>)> = Vec::new();
            let mut only_research = !served.is_empty();
            for s in served {
                let Some(d) = s.get("deployment").and_then(text_of) else {
                    only_research = false;
                    break;
                };
                let Some(node) = cat.deployment(&d) else {
                    // `names: deployments` has refused it already.
                    continue;
                };
                let why = reasons(cat, node);
                if why.is_empty() {
                    only_research = false;
                    break;
                }
                research.push((d, why));
            }
            if !only_research || research.is_empty() {
                continue;
            }
            let agent = line.get("agent").and_then(text_of).unwrap_or_default();
            let said: Vec<String> = research.iter().map(|(d, why)| format!("'{d}', which {}", why.join(" and "))).collect();
            diags.push(Diagnostic::error(
                BOUND_TO_RESEARCH,
                span_of(line, "model").unwrap_or_else(|| line.span.clone()),
                format!(
                    "The binding '{name}' binds the agent '{agent}' to '{model}', and '{model}' is \
                     served only by {}. A research deployment is checked and never bound: no call \
                     of this agent would reach '{model}'.",
                    joined(&said)
                ),
                format!(
                    "Bind '{agent}' to a model a released deployment serves, or serve '{model}' by \
                     one; a research package's deployment becomes bindable once every token its \
                     `requires:` names is listed at `stable` or `plugin` exposure by the pool's \
                     engine or a plugin installed into it (`records/engine-plugins/`)."
                ),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue(text: &str) -> (Node, pact_schema::Schema) {
        let doc = pact_doc::parse_yaml(text, camino::Utf8Path::new("catalog.yaml")).unwrap();
        let mut d = Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(super::super::lock::SPEC_SCHEMA, &mut d);
        (doc, schema)
    }

    #[test]
    fn only_research_is_never_bound() {
        assert!(never_bound("research"));
        assert!(!never_bound("released"));
        assert!(!never_bound("service"));
    }

    /// Mutation, measured: `bindable` returning `true` for a name with no
    /// deployment fails the third assertion; ignoring the reasons fails the
    /// second.
    #[test]
    fn a_deployment_is_bindable_only_when_nothing_makes_it_research() {
        let (doc, schema) = catalogue(
            "packages:\n  afd:\n    \"1\": {status: research}\n  pd:\n    \"2\": {status: released}\nengines:\n  e-r: {kind: research}\n  e-a: {kind: released}\ndeployments:\n  plain:\n    uses: [{package: pd, version: \"2\"}]\n    pools: {p: {engine: e-a}}\n  pinned:\n    uses: [{package: afd, version: \"1\"}]\n    pools: {p: {engine: e-r}, q: {engine: e-r}}\n",
        );
        let cat = Catalogue::new(&doc, &schema);
        assert!(bindable(&cat, "plain"));
        assert!(!bindable(&cat, "pinned"));
        assert!(!bindable(&cat, "nowhere"));
        assert_eq!(
            reasons(&cat, cat.deployment("pinned").unwrap()),
            vec!["uses the research package 'afd@1'".to_string(), "runs on the research engine 'e-r'".to_string()]
        );
    }

    const GATED: &str = "packages:\n  split:\n    \"1\":\n      status: research\n      roles: [servers]\n      requires: {servers: [unit-members.attend]}\nengines:\n  e:\n    kind: released\n    build: {version: \"1.0\"}\n    unit-members: {}\nrecords:\n  engine-plugins:\n    lift:\n      build: {version: \"0.1\"}\n      versions: [{engine: e, range: \">=1.0\"}]\n      tokens:\n        unit-members:\n          attend: {source: a readme, cadence: layer, EXPOSURE}\ndeployments:\n  d:\n    uses: [{package: split, version: \"1\", roles: {servers: s}}]\n    pools: {s: {engine: e}}\n";

    /// D8: the gate lifts at `stable` or `plugin` exposure only, and a
    /// package that requires nothing never lifts.
    ///
    /// Mutation, measured: lifting on any listing (ignoring the exposure)
    /// fails the `dev-flag` assertion; dropping the `any` guard (a package
    /// requiring nothing lifts) fails the last assertion.
    #[test]
    fn the_gate_lifts_only_at_stable_or_plugin_exposure() {
        for (exposure, lifts) in [("exposure: plugin", true), ("exposure: stable", true), ("exposure: dev-flag", false), ("exposure: internal-hook", false)] {
            let (doc, schema) = catalogue(&GATED.replace("EXPOSURE", exposure));
            let cat = Catalogue::new(&doc, &schema);
            assert_eq!(bindable(&cat, "d"), lifts, "{exposure}");
        }
        // No plugin at all: the gate waits for the member on 's'.
        let (doc, schema) = catalogue(&GATED.replace("      versions: [{engine: e, range: \">=1.0\"}]\n", "      versions: [{engine: other, range: \">=1.0\"}]\n").replace("EXPOSURE", "exposure: plugin"));
        let cat = Catalogue::new(&doc, &schema);
        let w = waits(&cat, cat.deployment("d").unwrap());
        assert_eq!(w, vec![("split@1".to_string(), vec![Wait { pool: "s".into(), token: "unit-members.attend".into(), listed_at: None }])]);
        // A research package that requires nothing waits for nothing, and never lifts.
        let (doc, schema) = catalogue(&GATED.replace("      requires: {servers: [unit-members.attend]}\n", "").replace("EXPOSURE", "exposure: plugin"));
        let cat = Catalogue::new(&doc, &schema);
        assert!(!bindable(&cat, "d"));
    }
}
