//! **ladder** — the start-up ladder (docs/101 §4.11f): what to try, in
//! order, when a member will not start. Each rung of `if-it-will-not-start:`
//! names the check that failed, is merged over the deployment as an RFC 7386
//! patch, and is checked as a whole deployment before anything runs; a rung
//! may change how, never what; and the last rung is the engine's own
//! defaults alone.
//!
//! Owner: slice S3 (phases 3-4).
//!
//! **A rung, applied** ([`apply`]): the merged deployment (packages already
//! merged in), with the rung's `then:` merged over it as RFC 7386 says — a
//! map merges key by key, `null` removes a key, anything else (a list
//! included) replaces what was there. A `stock: yes` rung first removes every
//! pool's `settings:` — the engine's own defaults alone — and then merges its
//! `then:`, which may not write settings back.
//!
//! **Checked as a whole deployment.** The catalogue is copied in memory with
//! that one deployment in it, its ladder and its `lock:` taken out (a lock is
//! of the deployment as written, not of a rung), and the schema and every
//! serving rule are run over it twice: once as written and once with the
//! rung applied. What the second run says that the first did not is the
//! rung's, and is reported at the rung's line — under the rule that said it,
//! its message saying which rung — or where the rung itself writes the line
//! at fault. Nothing is applied anywhere; the copy is dropped.
//!
//! **How, never what.** A rung may not change `promises:`, any
//! `keeps.<k>.kept-apart-by` or any `pools.<p>.models`. A rung that changes a
//! pool's `precision:` changes what the deployment answers, which only the
//! eval gate (docs/101 §7.1) may allow: it is reported as a note under the
//! same rule, saying the gate holds it, and not refused here.
//!
//! **What a rung's `when:` names**: a check the deployment's cluster lists
//! under `start-checks:`, or `boot-failed:<name>` for one of the
//! `boot-failures:` of the engine of one of the deployment's pools.
//!
//! Package fixtures are not checked here: a package that writes a ladder in
//! its shape is checked in every deployment that uses it.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-fallback-that-changes-the-promise` | a rung changes `promises:`, a `keeps.<k>.kept-apart-by` or a `pools.<p>.models` (error); a rung changes a `pools.<p>.precision` (note: held by the eval gate) |
//! | `serving/a-ladder-that-does-not-end-stock` | the last rung does not say `stock: yes`; a `stock: yes` rung writes `settings` |
//! | `serving/a-name-for-nothing` | a rung's `when:` names neither a `start-checks:` entry of the cluster nor `boot-failed:<name>` of a pool engine's `boot-failures:` |
//! | the rule that says it | the deployment with a rung applied is refused where the deployment as written is not |

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Severity, Span};
use pact_doc::{Entry, Map, Node, Value};

use super::{Catalogue, Merged, span_of, text_of};

const PROMISE: &str = "serving/a-fallback-that-changes-the-promise";
const STOCK: &str = "serving/a-ladder-that-does-not-end-stock";
const NOTHING: &str = "serving/a-name-for-nothing";

/// The deployment field the ladder is written in.
pub const FIELD: &str = "if-it-will-not-start";

/// What a `when:` says for a known boot failure: `boot-failed:<name>`.
pub const BOOT_FAILED: &str = "boot-failed:";

/// RFC 7386: `patch` merged over `target`. A map merges key by key, a
/// `null` removes the key, and any other value (a list too) replaces what
/// was there. Every line keeps the span it was written at.
pub fn merge_patch(target: &Node, patch: &Node) -> Node {
    let Some(p) = patch.as_map() else {
        return patch.clone();
    };
    let mut out: Map = target.as_map().cloned().unwrap_or_default();
    for (k, e) in p {
        if matches!(e.node.value, Value::Null) {
            out.shift_remove(k);
            continue;
        }
        let merged = match out.get(k) {
            Some(existing) => merge_patch(&existing.node, &e.node),
            None => merge_patch(&Node::null(e.node.span.clone()), &e.node),
        };
        match out.get_mut(k) {
            Some(existing) => existing.node = merged,
            None => {
                out.insert(k.clone(), Entry { key_span: e.key_span.clone(), node: merged });
            }
        }
    }
    let span = if target.as_map().is_some() { target.span.clone() } else { patch.span.clone() };
    Node::map(out, span)
}

/// Whether a rung says `stock: yes`.
pub fn is_stock(rung: &Node) -> bool {
    matches!(rung.get("stock").map(|n| &n.value), Some(Value::Bool(true)))
        || rung.get("stock").and_then(text_of).as_deref() == Some("yes")
}

/// The deployment with rung `rung` applied (see the module notes).
pub fn apply(deployment: &Node, rung: &Node) -> Node {
    let mut base = deployment.clone();
    if is_stock(rung)
        && let Some(pools) = base
            .as_map_mut()
            .and_then(|m| m.get_mut("pools"))
            .and_then(|e| e.node.as_map_mut())
    {
        for pool in pools.values_mut() {
            if let Some(p) = pool.node.as_map_mut() {
                p.shift_remove("settings");
            }
        }
    }
    match rung.get("then") {
        Some(then) if then.as_map().is_some() => merge_patch(&base, then),
        _ => base,
    }
}

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for m in merged.iter().filter(|m| !m.is_fixture) {
        let Some(rungs) = m.node.get(FIELD).and_then(Node::as_list) else {
            continue;
        };
        if rungs.is_empty() {
            continue;
        }
        let names = names_a_rung_may_use(cat, &m.node);
        let before = said(cat, &m.name, &m.node);
        for (i, rung) in rungs.iter().enumerate() {
            let n = i + 1;
            when_names_something(m, rung, n, &names, diags);
            stock_writes_no_settings(m, rung, n, diags);
            let applied = apply(&m.node, rung);
            how_never_what(m, rung, n, &applied, diags);
            as_a_whole(cat, m, rung, n, &applied, &before, diags);
        }
        if let Some(last) = rungs.last()
            && !is_stock(last)
        {
            diags.push(Diagnostic::error(
                STOCK,
                last.span.clone(),
                format!(
                    "The last rung of `{FIELD}:` in deployment '{}' is not `stock: yes`: when every rung has failed there \
                     is nothing left to try, where the engine's own defaults alone might still start.",
                    m.name
                ),
                "End the ladder with a rung that says `stock: yes` (and writes no settings), its `when:` naming the \
                 check it answers.",
            ));
        }
    }
}

/// The names a rung's `when:` may use: the cluster's `start-checks:` and
/// `boot-failed:<name>` of each pool engine's `boot-failures:`, sorted.
pub fn names_a_rung_may_use(cat: &Catalogue, deployment: &Node) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    if let Some(cluster) = deployment.get("cluster").and_then(text_of).and_then(|c| cat.cluster(&c)) {
        for k in cluster.get("start-checks").and_then(Node::as_map).into_iter().flatten().map(|(k, _)| k) {
            out.insert(k.clone());
        }
    }
    for (_, pool) in deployment.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let Some(engine) = pool.node.get("engine").and_then(text_of).and_then(|e| cat.engine(&e)) else {
            continue;
        };
        for (k, _) in engine.get("boot-failures").and_then(Node::as_map).into_iter().flatten() {
            out.insert(format!("{BOOT_FAILED}{k}"));
        }
    }
    out.into_iter().collect()
}

fn when_names_something(m: &Merged, rung: &Node, n: usize, names: &[String], diags: &mut Diagnostics) {
    let (Some(when), Some(span)) = (rung.get("when").and_then(text_of), span_of(rung, "when")) else {
        return;
    };
    if names.contains(&when) {
        return;
    }
    let known = if names.is_empty() {
        "the cluster lists no `start-checks:` and no pool's engine lists `boot-failures:`".to_string()
    } else {
        format!("it may name {}", names.iter().map(|w| format!("'{w}'")).collect::<Vec<_>>().join(", "))
    };
    diags.push(Diagnostic::error(
        NOTHING,
        span,
        format!(
            "Rung {n} of `{FIELD}:` in deployment '{}' is tried `when: {when}`, which names no check of its cluster and \
             no known boot failure of its engines, so nothing would ever set it off; {known}.",
            m.name
        ),
        "Name a check the cluster lists under `start-checks:`, or `boot-failed:<name>` for one of the pool engine's \
         `boot-failures:` — or add the check to the cluster's `start-checks:`.",
    ));
}

/// Whether a node writes `settings` anywhere below it.
fn writes_settings(node: &Node) -> Option<Span> {
    for (k, e) in node.as_map().into_iter().flatten() {
        if k == "settings" {
            return Some(e.key_span.clone());
        }
        if let Some(s) = writes_settings(&e.node) {
            return Some(s);
        }
    }
    None
}

fn stock_writes_no_settings(m: &Merged, rung: &Node, n: usize, diags: &mut Diagnostics) {
    if !is_stock(rung) {
        return;
    }
    let Some(span) = rung.get("then").and_then(writes_settings) else {
        return;
    };
    diags.push(Diagnostic::error(
        STOCK,
        span,
        format!(
            "Rung {n} of `{FIELD}:` in deployment '{}' says `stock: yes` and writes settings: a stock rung is the \
             engine's own defaults alone, so it has none to write.",
            m.name
        ),
        "Take the settings out of the stock rung's `then:`, or move them to a rung before it that is not stock.",
    ));
}

/// `(path, value)` of one deployment, sorted by path.
type Places = Vec<(String, serde_json::Value)>;

/// The places a rung may not change, `(path, value)` of one deployment,
/// sorted by path: `promises`, each `keeps.<k>.kept-apart-by`, each
/// `pools.<p>.models`. Then, apart, each `pools.<p>.precision`.
fn what(deployment: &Node) -> (Places, Places) {
    let json = |n: Option<&Node>| n.map_or(serde_json::Value::Null, Node::to_json);
    let mut fixed = vec![("promises".to_string(), json(deployment.get("promises")))];
    for (k, e) in deployment.get("keeps").and_then(Node::as_map).into_iter().flatten() {
        fixed.push((format!("keeps.{k}.kept-apart-by"), json(e.node.get("kept-apart-by"))));
    }
    let mut precision = Vec::new();
    for (p, e) in deployment.get("pools").and_then(Node::as_map).into_iter().flatten() {
        fixed.push((format!("pools.{p}.models"), json(e.node.get("models"))));
        precision.push((format!("pools.{p}.precision"), json(e.node.get("precision"))));
    }
    fixed.sort_by(|a, b| a.0.cmp(&b.0));
    precision.sort_by(|a, b| a.0.cmp(&b.0));
    (fixed, precision)
}

/// The paths of `before` whose value differs in `after`, either side
/// missing reading as `null`.
fn changed(before: &[(String, serde_json::Value)], after: &[(String, serde_json::Value)]) -> Vec<String> {
    let mut paths: BTreeSet<&String> = before.iter().map(|(p, _)| p).collect();
    paths.extend(after.iter().map(|(p, _)| p));
    let value = |side: &[(String, serde_json::Value)], p: &str| {
        side.iter().find(|(q, _)| q == p).map_or(serde_json::Value::Null, |(_, v)| v.clone())
    };
    paths
        .into_iter()
        .filter(|p| value(before, p) != value(after, p))
        .cloned()
        .collect()
}

fn how_never_what(m: &Merged, rung: &Node, n: usize, applied: &Node, diags: &mut Diagnostics) {
    let (fixed_before, precision_before) = what(&m.node);
    let (fixed_after, precision_after) = what(applied);
    let place = |path: &str| {
        rung.get("then")
            .and_then(|t| span_of(t, path))
            .or_else(|| span_of(rung, "then"))
            .unwrap_or_else(|| rung.span.clone())
    };
    for path in changed(&fixed_before, &fixed_after) {
        diags.push(Diagnostic::error(
            PROMISE,
            place(&path),
            format!(
                "Rung {n} of `{FIELD}:` in deployment '{}' changes `{path}`: a rung may change how the deployment \
                 starts, never what it serves, what it promises or whose state it keeps apart.",
                m.name
            ),
            format!(
                "Take `{path}` out of the rung's `then:`. If the deployment cannot start without it, the deployment \
                 itself has to change, as a new revision."
            ),
        ));
    }
    for path in changed(&precision_before, &precision_after) {
        diags.push(Diagnostic::note(
            PROMISE,
            place(&path),
            format!(
                "Rung {n} of `{FIELD}:` in deployment '{}' changes `{path}`, which may change its answers: it is \
                 allowed only under the eval gate (docs/101 §7.1), which holds the rung until the bound workspaces' \
                 suites pass on it.",
                m.name
            ),
            "Nothing to do here: the gate decides when the rung is reached. Take the precision out of the rung to \
             start without waiting on the gate.",
        ));
    }
}

/// The diagnostic's identity, for telling what a rung added.
type Said = (Severity, &'static str, String, usize, usize, String);

fn id(d: &Diagnostic) -> Said {
    (d.severity, d.rule, d.span.file.to_string(), d.span.line, d.span.col, d.message.clone())
}

/// Everything the schema and the serving rules say of a catalogue holding
/// `deployment` alone as deployment `name` (its ladder and lock taken out,
/// the packages' fixtures too).
fn said(cat: &Catalogue, name: &str, deployment: &Node) -> Vec<Diagnostic> {
    let mut deployment = deployment.clone();
    if let Some(d) = deployment.as_map_mut() {
        d.shift_remove(FIELD);
        d.shift_remove("lock");
    }
    let mut root = cat.root.clone();
    let Some(map) = root.as_map_mut() else {
        return Vec::new();
    };
    if let Some(e) = map.get_mut("deployments") {
        let key_span = e.node.as_map().and_then(|m| m.get(name)).map_or_else(|| e.key_span.clone(), |x| x.key_span.clone());
        let mut only = Map::new();
        only.insert(name.to_string(), Entry { key_span, node: deployment });
        e.node = Node::map(only, e.node.span.clone());
    }
    if let Some(packages) = map.get_mut("packages").and_then(|e| e.node.as_map_mut()) {
        for versions in packages.values_mut() {
            for version in versions.node.as_map_mut().into_iter().flat_map(|v| v.values_mut()) {
                if let Some(p) = version.node.as_map_mut() {
                    p.shift_remove("fixtures");
                }
            }
        }
    }
    let mut d = Diagnostics::new();
    if cat.schema.group("catalog").is_some() {
        cat.schema.validate(&root, "catalog", &mut d);
    }
    super::check(&root, cat.schema, &mut d);
    d.items().to_vec()
}

/// The last line any node below `node` is written on, in `node`'s file.
fn last_line(node: &Node) -> usize {
    let mut line = node.span.line;
    match &node.value {
        Value::Map(m) => {
            for e in m.values() {
                line = line.max(e.key_span.line).max(last_line(&e.node));
            }
        }
        Value::List(items) => {
            for i in items {
                line = line.max(last_line(i));
            }
        }
        _ => {}
    }
    line
}

fn as_a_whole(
    cat: &Catalogue,
    m: &Merged,
    rung: &Node,
    n: usize,
    applied: &Node,
    before: &[Diagnostic],
    diags: &mut Diagnostics,
) {
    let known: BTreeSet<Said> = before.iter().map(id).collect();
    let when = rung.get("when").and_then(text_of).unwrap_or_default();
    let (first, last) = (rung.span.line, last_line(rung));
    let rung_span = span_of(rung, "then").unwrap_or_else(|| rung.span.clone());
    for d in said(cat, &m.name, applied) {
        if known.contains(&id(&d)) {
            continue;
        }
        let in_rung = d.span.file == rung.span.file && (first..=last).contains(&d.span.line);
        let span = if in_rung { d.span.clone() } else { rung_span.clone() };
        let mut out = Diagnostic::new(
            d.severity,
            d.rule,
            span,
            format!(
                "With rung {n} of `{FIELD}:` (`when: {when}`) merged over it, deployment '{}' is not sound: {}",
                m.name, d.message
            ),
            format!("{} Or change rung {n}'s `then:` so the deployment it makes checks as a whole.", d.fix.trim_end()),
        );
        if !in_rung {
            out = out.with_related(d.span.clone(), "where the deployment with the rung applied is refused");
        }
        diags.push(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serving::{at, words};

    fn doc(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("d.yaml")).unwrap()
    }

    /// RFC 7386: maps merge, `null` removes, a list replaces.
    ///
    /// Mutation, measured: keeping a `null` instead of removing the key fails
    /// it (the `b` line).
    #[test]
    fn a_rung_merges_as_a_merge_patch() {
        let target = doc("a: {x: 1, y: 2}\nb: 3\nmodels: [m1, m2]\n");
        let patch = doc("a: {y: 5, z: 6}\nb: null\nmodels: [m3]\n");
        let out = merge_patch(&target, &patch).to_json();
        assert_eq!(out, serde_json::json!({"a": {"x": 1, "y": 5, "z": 6}, "models": ["m3"]}));
    }

    /// A stock rung drops every pool's settings before its own patch.
    ///
    /// Mutation, measured: not removing `settings` for a stock rung fails it.
    #[test]
    fn a_stock_rung_is_the_engine_defaults_alone() {
        let d = doc("pools:\n  p:\n    engine: e\n    settings: {a.b: '1'}\n");
        let rung = doc("when: x\nbecause: y\nstock: yes\n");
        let out = apply(&d, &rung).to_json();
        assert_eq!(out, serde_json::json!({"pools": {"p": {"engine": "e"}}}));
        let not_stock = doc("when: x\nbecause: y\nthen: {pools: {p: {settings: {a.b: '2'}}}}\n");
        assert_eq!(at(&apply(&d, &not_stock), "pools.p.settings.a.b").and_then(text_of).as_deref(), Some("2"));
        assert!(words(None).is_empty());
    }

    /// What a rung may not change is read off both sides.
    ///
    /// Mutation, measured: not reading the pools' `models` fails it.
    #[test]
    fn a_change_of_models_or_tenancy_is_found() {
        let d = doc("promises: {first-reply-within: 1s}\nkeeps: {k: {kept-apart-by: tenant}}\npools: {p: {models: [a]}}\n");
        let rung = doc("when: x\nbecause: y\nthen: {pools: {p: {models: [b]}}, keeps: {k: {kept-apart-by: null}}}\n");
        let (b, _) = what(&d);
        let (a, _) = what(&apply(&d, &rung));
        assert_eq!(changed(&b, &a), ["keeps.k.kept-apart-by", "pools.p.models"]);
    }
}
