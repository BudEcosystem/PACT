//! **Bindings and verdicts** — the eval gate's host records (docs/101 §7.1,
//! docs/102 §6.11).
//!
//! `bindings/<name>.yaml` is what the resolver recorded when it bound a
//! workspace here: the workspace by name and digest (never by a path on a
//! machine), each agent and the model it is bound to, the workspace's suite
//! by digest with its number of cases and its bar, and the models that grade
//! its judged rules. `verdicts/<name>.yaml` is one gate run's result: the key
//! it was run under and what each bound workspace's suite found. Both are
//! read here, and by the gate in `pact-control` through [`bindings`] and
//! [`verdicts`], so the two read them one way.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-binding-that-does-not-read` | a binding's `digest:` or its suite's `digest:` is not `sha256:` and 64 lowercase hex digits; two bindings name one workspace |
//! | `serving/a-verdict-that-does-not-read` | a verdict's key is not well formed — `revision:` not `sha256:…@sha256:…`, a part not `sha256:…` (a suite may be `none`: the workspace has none), or `digest:` not the digest of its parts ([`key_digest`]): a part edited by hand; or a result says `passed: yes` and names failed cases |
//! | `serving/a-verdict-for-a-workspace-not-bound` | a verdict's `results:` or `key.suites:` names a workspace no binding names |
//!
//! That a binding's models exist is the schema's (`names: models`).
//!
//! [`suite_fact`], [`workspace_digest`] and [`judges_of`] read a loaded
//! workspace the way a binding records it, so a test (and later the
//! resolver) holds a binding record equal to the workspace it names.
//!
//! Owner: slice S9 (phases 3-4).

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Node, Value};
use serde_json::json;

use super::resolved::json::digest_of;
use super::{Catalogue, Merged, text_of, words};

/// A binding whose digests do not read, or a second binding of a workspace.
pub const DOES_NOT_READ: &str = "serving/a-binding-that-does-not-read";
/// A verdict whose key is not well formed or whose results contradict.
pub const VERDICT_DOES_NOT_READ: &str = "serving/a-verdict-that-does-not-read";
/// A verdict about a workspace nothing binds.
pub const NOT_BOUND: &str = "serving/a-verdict-for-a-workspace-not-bound";

/// What a key gives as the suite of a workspace that has none.
pub const NO_SUITE: &str = "none";

/// A workspace's eval suite as a binding records it (`suite:`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuiteFact {
    /// `sha256:` of the suite (the workspace's `evals:` block, canonical).
    pub digest: String,
    /// How many cases it has.
    pub cases: u64,
    /// Its bar, as written (`70%`).
    pub must_pass: Option<String>,
}

/// One agent and the model it is bound to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BoundAgent {
    pub agent: String,
    pub model: String,
    /// Its `served-as:`, when one of its loop's stages is served by a
    /// deployment: `<loop path>@<deployment>#<rewrite>` (`-` for none). A
    /// served form answers otherwise than the agent's own loop, so it is part
    /// of what a verdict vouched for ([`bound_set_entry`]).
    pub served_as: Option<String>,
}

/// One workspace's entry of a bound set: the workspace, its digest, and the
/// `served-as` forms its agents are bound with (sorted). With none, the
/// entry is `(workspace, digest)` as [`bound_set_digest`] always took it.
pub type BoundSetEntry = (String, Option<String>, Vec<String>);

/// The entry of a binding in a bound set ([`BoundSetEntry`]).
pub fn bound_set_entry(b: &BindingRecord) -> BoundSetEntry {
    let mut served: Vec<String> = b.binds.iter().filter_map(|a| a.served_as.as_ref().map(|s| format!("{}={s}", a.agent))).collect();
    served.sort();
    served.dedup();
    (b.workspace.clone(), b.digest.clone(), served)
}

/// [`bound_set_digest`] of entries that may carry served forms: an entry
/// with none is written as `bound_set_digest` writes it, so a bound set
/// with no served loop keeps its digest; one with any adds them, so a
/// verdict taken while every agent ran its own loop never vouches for a
/// served one.
pub fn bound_set_digest_of(entries: &[BoundSetEntry]) -> String {
    let mut entries = entries.to_vec();
    entries.sort();
    entries.dedup();
    let list: Vec<serde_json::Value> = entries
        .iter()
        .map(|(w, d, s)| if s.is_empty() { json!({"workspace": w, "digest": d}) } else { json!({"workspace": w, "digest": d, "served-as": s}) })
        .collect();
    digest_of(&serde_json::Value::Array(list))
}

/// One `bindings/<name>.yaml`, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingRecord {
    /// The file's name.
    pub name: String,
    pub workspace: String,
    pub digest: Option<String>,
    /// Sorted.
    pub binds: Vec<BoundAgent>,
    /// `None`: the workspace has no suite (it cannot vouch).
    pub suite: Option<SuiteFact>,
    /// Sorted, once each.
    pub judges: Vec<String>,
}

impl BindingRecord {
    /// The models its agents are bound to, sorted, once each.
    pub fn models(&self) -> BTreeSet<String> {
        self.binds.iter().map(|b| b.model.clone()).collect()
    }
}

/// What one bound workspace's suite found in one gate run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictResult {
    pub passed: bool,
    pub cases_run: Option<u64>,
    /// The cases that failed, sorted.
    pub failed: Vec<String>,
}

/// One `verdicts/<name>.yaml`, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictRecord {
    /// The file's name.
    pub name: String,
    pub revision: String,
    pub bound_set: String,
    pub suites: BTreeMap<String, String>,
    pub judges: BTreeMap<String, String>,
    pub digest: String,
    /// `full` or `smoke`.
    pub gate: String,
    pub dark: bool,
    pub results: BTreeMap<String, VerdictResult>,
}

/// Whether `text` is `sha256:` and 64 lowercase hex digits.
pub fn is_sha256(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    })
}

/// Whether `text` reads as a revision: `sha256:…@sha256:…`, the deployment's
/// digest and its lock's.
pub fn is_revision(text: &str) -> bool {
    text.split_once('@')
        .is_some_and(|(spec, lock)| is_sha256(spec) && is_sha256(lock))
}

/// The digest of a set of bound workspaces: `sha256:` over the canonical
/// form of the `(workspace, digest)` pairs, sorted by workspace.
pub fn bound_set_digest(pairs: &[(String, Option<String>)]) -> String {
    let mut pairs = pairs.to_vec();
    pairs.sort();
    pairs.dedup();
    let list: Vec<serde_json::Value> = pairs
        .iter()
        .map(|(w, d)| json!({"workspace": w, "digest": d}))
        .collect();
    digest_of(&serde_json::Value::Array(list))
}

/// The digest a verdict key is filed under: `sha256:` over the canonical
/// form of `{revision, bound-set, suites, judges}`.
pub fn key_digest(
    revision: &str,
    bound_set: &str,
    suites: &BTreeMap<String, String>,
    judges: &BTreeMap<String, String>,
) -> String {
    digest_of(&json!({
        "revision": revision,
        "bound-set": bound_set,
        "suites": suites,
        "judges": judges,
    }))
}

/// One judge's part of a key: `sha256:` over its catalogue row (its
/// canonical digest; `null` for a model this catalogue has no row of) and the
/// revision of the deployment that serves it (`null` when none here does).
pub fn judge_digest(row: Option<&Node>, deployment: Option<&str>) -> String {
    digest_of(&json!({
        "row": row.map(pact_doc::digest),
        "deployment": deployment,
    }))
}

/// A workspace's digest as a binding records it: the canonical digest of the
/// loaded workspace document.
pub fn workspace_digest(workspace: &Node) -> String {
    pact_doc::digest(workspace)
}

/// The suite of a loaded workspace — its `evals:` block — as a binding
/// records it, or `None` for a workspace with no suite.
pub fn suite_fact(workspace: &Node) -> Option<SuiteFact> {
    let evals = workspace.get("evals")?;
    let cases = match evals.get("cases").map(|c| &c.value) {
        Some(Value::Map(m)) => m.len(),
        Some(Value::List(l)) => l.len(),
        _ => 0,
    };
    Some(SuiteFact {
        digest: pact_doc::digest(evals),
        cases: u64::try_from(cases).unwrap_or(u64::MAX),
        must_pass: evals.get("must-pass").and_then(text_of),
    })
}

/// The models a loaded workspace's suite is graded by (`evals.graded-by`),
/// sorted, once each.
pub fn judges_of(workspace: &Node) -> Vec<String> {
    let set: BTreeSet<String> = words(workspace.get("evals").and_then(|e| e.get("graded-by")))
        .into_iter()
        .collect();
    set.into_iter().collect()
}

fn text(n: &Node, key: &str) -> Option<String> {
    n.get(key).and_then(text_of)
}

fn says_yes(n: Option<&Node>) -> bool {
    n.and_then(text_of)
        .is_some_and(|t| t == "yes" || t == "true")
}

fn text_map(n: Option<&Node>) -> BTreeMap<String, String> {
    n.and_then(Node::as_map)
        .map(|m| {
            m.iter()
                .filter_map(|(k, e)| Some((k.clone(), text_of(&e.node)?)))
                .collect()
        })
        .unwrap_or_default()
}

fn binding_of(name: &str, n: &Node) -> BindingRecord {
    let mut binds: Vec<BoundAgent> = n
        .get("binds")
        .and_then(Node::as_list)
        .unwrap_or_default()
        .iter()
        .filter_map(|b| {
            let served_as = b.get("served-as").map(|s| {
                format!(
                    "{}@{}#{}",
                    text(s, "loop").unwrap_or_default(),
                    text(s, "deployment").unwrap_or_default(),
                    text(s, "rewrite").unwrap_or_else(|| "-".to_string())
                )
            });
            Some(BoundAgent {
                agent: text(b, "agent")?,
                model: text(b, "model")?,
                served_as,
            })
        })
        .collect();
    binds.sort();
    binds.dedup();
    let suite = n.get("suite").and_then(|s| {
        Some(SuiteFact {
            digest: text(s, "digest")?,
            cases: text(s, "cases").and_then(|c| c.parse().ok()).unwrap_or(0),
            must_pass: text(s, "must-pass"),
        })
    });
    let judges: BTreeSet<String> = words(n.get("judges")).into_iter().collect();
    BindingRecord {
        name: name.to_string(),
        workspace: text(n, "workspace").unwrap_or_else(|| name.to_string()),
        digest: text(n, "digest"),
        binds,
        suite,
        judges: judges.into_iter().collect(),
    }
}

/// Every binding of the catalogue, sorted by file name.
pub fn bindings(cat: &Catalogue) -> Vec<BindingRecord> {
    let mut out: Vec<BindingRecord> = cat
        .bindings()
        .into_iter()
        .flatten()
        .map(|(name, e)| binding_of(name, &e.node))
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn verdict_of(name: &str, n: &Node) -> VerdictRecord {
    let key = n.get("key");
    let part = |field: &str| key.and_then(|k| text(k, field)).unwrap_or_default();
    let results = n
        .get("results")
        .and_then(Node::as_map)
        .map(|m| {
            m.iter()
                .map(|(w, e)| {
                    let mut failed = words(e.node.get("failed"));
                    failed.sort();
                    (
                        w.clone(),
                        VerdictResult {
                            passed: says_yes(e.node.get("passed")),
                            cases_run: text(&e.node, "cases-run").and_then(|c| c.parse().ok()),
                            failed,
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    VerdictRecord {
        name: name.to_string(),
        revision: part("revision"),
        bound_set: part("bound-set"),
        suites: text_map(key.and_then(|k| k.get("suites"))),
        judges: text_map(key.and_then(|k| k.get("judges"))),
        digest: part("digest"),
        gate: text(n, "gate").unwrap_or_default(),
        dark: says_yes(n.get("dark")),
        results,
    }
}

/// Every verdict of the catalogue, sorted by file name.
pub fn verdicts(cat: &Catalogue) -> Vec<VerdictRecord> {
    let mut out: Vec<VerdictRecord> = cat
        .verdicts()
        .into_iter()
        .flatten()
        .map(|(name, e)| verdict_of(name, &e.node))
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn line(n: &Node, key: &str) -> Span {
    n.as_map()
        .and_then(|m| m.get(key))
        .map(|e| e.key_span.clone())
        .unwrap_or_else(|| n.span.clone())
}

const DIGEST_FIX: &str = "Write it as `pact` computes it: `sha256:` and 64 lowercase hex digits.";

/// Every rule of this file, over the catalogue's bindings and verdicts.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let _ = merged;
    let mut bound: BTreeMap<String, String> = BTreeMap::new();
    for (name, e) in cat.bindings().into_iter().flatten() {
        let n = &e.node;
        let b = binding_of(name, n);
        if let Some(d) = &b.digest
            && !is_sha256(d)
        {
            diags.push(Diagnostic::error(
                DOES_NOT_READ,
                line(n, "digest"),
                format!("The binding `{name}` gives the workspace `{}` the digest `{d}`, which does not read as a digest, so no verdict could be keyed by it.", b.workspace),
                DIGEST_FIX.to_string(),
            ));
        }
        if let Some(s) = n.get("suite")
            && let Some(d) = text(s, "digest")
            && !is_sha256(&d)
        {
            diags.push(Diagnostic::error(
                DOES_NOT_READ,
                line(s, "digest"),
                format!("The binding `{name}` gives the suite of `{}` the digest `{d}`, which does not read as a digest, so a changed suite could not be told from the one that passed.", b.workspace),
                DIGEST_FIX.to_string(),
            ));
        }
        if let Some(first) = bound.get(&b.workspace) {
            diags.push(Diagnostic::error(
                DOES_NOT_READ,
                line(n, "workspace"),
                format!("The bindings `{first}` and `{name}` both bind the workspace `{}`, so which suite and which agents it brings to the gate is said twice.", b.workspace),
                format!("Keep one binding of `{}`, with every agent under its `binds:`.", b.workspace),
            ));
        } else {
            bound.insert(b.workspace.clone(), name.clone());
        }
    }
    for (name, e) in cat.verdicts().into_iter().flatten() {
        verdict_rules(name, &e.node, &bound, diags);
    }
}

fn verdict_rules(name: &str, n: &Node, bound: &BTreeMap<String, String>, diags: &mut Diagnostics) {
    let v = verdict_of(name, n);
    let key = n.get("key").unwrap_or(n);
    let mut parts_read = true;
    if !is_revision(&v.revision) {
        parts_read = false;
        diags.push(Diagnostic::error(
            VERDICT_DOES_NOT_READ,
            line(key, "revision"),
            format!("The verdict `{name}` was run against the revision `{}`, which does not read as `sha256:<deployment digest>@sha256:<lock digest>`, so it could never match a revision.", v.revision),
            "Write the revision as the gate keys it: the deployment's digest, `@`, and its lock's digest.".to_string(),
        ));
    }
    let mut bad: Vec<String> = Vec::new();
    if !is_sha256(&v.bound_set) {
        bad.push("`bound-set`".to_string());
    }
    for (w, d) in &v.suites {
        if !is_sha256(d) && d != NO_SUITE {
            bad.push(format!("`suites.{w}`"));
        }
    }
    for (m, d) in &v.judges {
        if !is_sha256(d) {
            bad.push(format!("`judges.{m}`"));
        }
    }
    if !bad.is_empty() {
        parts_read = false;
        diags.push(Diagnostic::error(
            VERDICT_DOES_NOT_READ,
            key.span.clone(),
            format!(
                "The verdict `{name}` keys {} by something that does not read as a digest.",
                bad.join(", ")
            ),
            DIGEST_FIX.to_string(),
        ));
    }
    if parts_read {
        let want = key_digest(&v.revision, &v.bound_set, &v.suites, &v.judges);
        if v.digest != want {
            diags.push(Diagnostic::error(
                VERDICT_DOES_NOT_READ,
                line(key, "digest"),
                format!("The verdict `{name}` says its key's digest is `{}`, and the digest of its parts is `{want}`: a part was changed after the run, so the verdict is not about what its key says.", v.digest),
                "Run the gate again under the key as it is now; never edit a verdict's key by hand.".to_string(),
            ));
        }
    }
    let results = n.get("results").and_then(Node::as_map);
    for (w, r) in &v.results {
        if r.passed && !r.failed.is_empty() {
            let at = results
                .and_then(|m| m.get(w))
                .map(|e| e.key_span.clone())
                .unwrap_or_else(|| n.span.clone());
            diags.push(Diagnostic::error(
                VERDICT_DOES_NOT_READ,
                at,
                format!("The verdict `{name}` says `{w}` passed and names failed cases ({}): one of the two is wrong.", r.failed.join(", ")),
                "Write `passed: no` when a case the workspace's bar counts failed, or leave `failed:` out.".to_string(),
            ));
        }
    }
    let named: BTreeSet<&String> = v.results.keys().chain(v.suites.keys()).collect();
    for w in named {
        if bound.contains_key(w.as_str()) {
            continue;
        }
        let at = results
            .and_then(|m| m.get(w.as_str()))
            .map(|e| e.key_span.clone())
            .unwrap_or_else(|| key.span.clone());
        let mut have: Vec<&String> = bound.keys().collect();
        have.sort();
        diags.push(Diagnostic::error(
            NOT_BOUND,
            at,
            format!(
                "The verdict `{name}` speaks for the workspace `{w}`, and no binding under `bindings/` names it, so what it says could gate nothing{}.",
                if have.is_empty() {
                    String::new()
                } else {
                    format!(" (bound: {})", have.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", "))
                }
            ),
            format!("Name a workspace that is bound, or add `bindings/{w}.yaml` as the resolver records it."),
        ));
    }
}


// ---------------------------------------------------------------------------
// The bound set (docs/101 §7.1, docs/102 §6.11): the workspaces whose evals a
// change of a deployment must pass. Read here so the gate, the air-gap
// bundle, the edge profile's checks and the lock read one bound set.
//
// A workspace is bound **directly** when one of its agents is bound
// (`bindings/<w>.yaml` `binds[].model`) to a model whose row names the
// deployment under `served-by`. It is bound **through a fallback** when one
// of its agents is bound to a model served by another deployment whose
// callers may fall back (`callers.<c>.falls-back-to`) to a model this one
// serves. A workspace bound both ways is bound directly.

/// How a workspace's calls reach the deployment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Via {
    /// Its agents are bound to these models, which the deployment serves.
    Served(Vec<String>),
    /// Its agents are bound to `models`, served by `deployment`, whose
    /// callers may fall back to `to`, which this deployment serves.
    Fallback {
        deployment: String,
        models: Vec<String>,
        to: Vec<String>,
    },
}

/// One bound workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub record: BindingRecord,
    pub via: Via,
}

impl Bound {
    pub fn workspace(&self) -> &str {
        &self.record.workspace
    }

    pub fn through_fallback(&self) -> bool {
        matches!(self.via, Via::Fallback { .. })
    }
}

/// The model rows that name `deployment` under `served-by`, sorted.
pub fn served_by(cat: &Catalogue, deployment: &str) -> BTreeSet<String> {
    cat.models()
        .into_iter()
        .flatten()
        .filter(|(_, row)| deployments_of(&row.node).contains(deployment))
        .map(|(name, _)| name.clone())
        .collect()
}

/// The models a change of `deployment` can move the answers of: those it
/// serves, and those served by another deployment whose callers may fall
/// back to one it serves (a call to such a model can be answered by this
/// deployment). The closure a judge must be outside of, worked out as
/// [`bound`] works out the bound set.
pub fn moved_by(cat: &Catalogue, deployment: &str) -> BTreeSet<String> {
    let here = served_by(cat, deployment);
    let mut out = here.clone();
    let mut others: Vec<String> = cat.deployments().into_iter().flatten().map(|(n, _)| n.clone()).collect();
    others.sort();
    for other in others.iter().filter(|o| o.as_str() != deployment) {
        if fallbacks_of(cat, other).into_values().flatten().any(|m| here.contains(&m)) {
            out.extend(served_by(cat, other));
        }
    }
    out
}

/// The deployments a model row's `served-by` names.
pub fn deployments_of(row: &Node) -> BTreeSet<String> {
    row.get("served-by")
        .and_then(Node::as_list)
        .unwrap_or_default()
        .iter()
        .filter_map(|s| s.get("deployment").and_then(text_of))
        .collect()
}

/// Every model `deployment`'s callers may fall back to, by caller class.
pub fn fallbacks_of(cat: &Catalogue, deployment: &str) -> BTreeMap<String, Vec<String>> {
    cat.deployment(deployment)
        .and_then(|d| d.get("callers"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .map(|(c, e)| (c.clone(), words(e.node.get("falls-back-to"))))
        .filter(|(_, to)| !to.is_empty())
        .collect()
}

/// The workspaces bound to what `deployment` serves, directly or through a
/// fallback, sorted by workspace.
pub fn bound(cat: &Catalogue, deployment: &str) -> Vec<Bound> {
    let here = served_by(cat, deployment);
    let records = bindings(cat);
    let mut out: BTreeMap<String, Bound> = BTreeMap::new();
    for r in &records {
        let models: Vec<String> = r.models().intersection(&here).cloned().collect();
        if !models.is_empty() {
            out.entry(r.workspace.clone()).or_insert_with(|| Bound {
                record: r.clone(),
                via: Via::Served(models),
            });
        }
    }
    let mut others: Vec<String> = cat
        .deployments()
        .into_iter()
        .flatten()
        .map(|(n, _)| n.clone())
        .collect();
    others.sort();
    for other in others.iter().filter(|o| o.as_str() != deployment) {
        let to: BTreeSet<String> = fallbacks_of(cat, other)
            .into_values()
            .flatten()
            .filter(|m| here.contains(m))
            .collect();
        if to.is_empty() {
            continue;
        }
        let theirs = served_by(cat, other);
        for r in &records {
            let models: Vec<String> = r.models().intersection(&theirs).cloned().collect();
            if models.is_empty() || out.contains_key(&r.workspace) {
                continue;
            }
            out.insert(
                r.workspace.clone(),
                Bound {
                    record: r.clone(),
                    via: Via::Fallback {
                        deployment: other.clone(),
                        models,
                        to: to.iter().cloned().collect(),
                    },
                },
            );
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: char) -> String {
        format!("sha256:{}", c.to_string().repeat(64))
    }

    /// Mutation measured: accepting upper-case hex, or a digest one digit
    /// short, fails this.
    #[test]
    fn a_digest_is_sha256_and_sixty_four_lowercase_hex_digits() {
        assert!(is_sha256(&hex('a')));
        assert!(!is_sha256(&hex('A')));
        assert!(!is_sha256(&format!("sha256:{}", "a".repeat(63))));
        assert!(!is_sha256(&"a".repeat(64)));
        assert!(is_revision(&format!("{}@{}", hex('1'), hex('2'))));
        assert!(!is_revision(&hex('1')));
    }

    /// Mutation measured: leaving a part out of [`key_digest`] (judges) or
    /// keying the bound set in the order it was given fails this.
    #[test]
    fn every_part_of_a_key_moves_its_digest_and_order_does_not() {
        let suites: BTreeMap<String, String> = [("w".to_string(), hex('3'))].into();
        let judges: BTreeMap<String, String> = [("j".to_string(), hex('4'))].into();
        let base = key_digest(&hex('1'), &hex('2'), &suites, &judges);
        assert!(is_sha256(&base));
        assert_ne!(base, key_digest(&hex('9'), &hex('2'), &suites, &judges));
        assert_ne!(base, key_digest(&hex('1'), &hex('9'), &suites, &judges));
        assert_ne!(
            base,
            key_digest(&hex('1'), &hex('2'), &BTreeMap::new(), &judges)
        );
        assert_ne!(
            base,
            key_digest(&hex('1'), &hex('2'), &suites, &BTreeMap::new())
        );
        let a = bound_set_digest(&[("a".into(), Some(hex('1'))), ("b".into(), None)]);
        let b = bound_set_digest(&[("b".into(), None), ("a".into(), Some(hex('1')))]);
        assert_eq!(a, b, "the bound set is a set");
        assert_ne!(a, bound_set_digest(&[("a".into(), Some(hex('1')))]));
    }

    /// Mutation measured: counting a suite's rules as its cases, or digesting
    /// the whole workspace as its suite, fails this.
    #[test]
    fn a_suite_is_the_workspaces_evals_block() {
        let ws = pact_doc::parse_yaml(
            "name: w\nevals:\n  must-pass: 70%\n  graded-by: judge-a\n  rules:\n    - {must-say-one-of: [a, b]}\n  cases:\n    one: {when: x}\n    two: {when: y}\n",
            camino::Utf8Path::new("workspace.yaml"),
        )
        .unwrap();
        let s = suite_fact(&ws).unwrap();
        assert_eq!(s.cases, 2);
        assert_eq!(s.must_pass.as_deref(), Some("70%"));
        assert_eq!(s.digest, pact_doc::digest(ws.get("evals").unwrap()));
        assert_ne!(s.digest, workspace_digest(&ws));
        assert_eq!(judges_of(&ws), vec!["judge-a".to_string()]);
        let none =
            pact_doc::parse_yaml("name: w\n", camino::Utf8Path::new("workspace.yaml")).unwrap();
        assert_eq!(suite_fact(&none), None);
    }
}
