//! **Rollback** (docs/102 §8.4): a revision with `restores:
//! <revision>@sha256:<lock digest>`.
//!
//! - It **pre-empts** any in-flight plan at rollback priority, whatever that
//!   plan's `when-superseded` says (`fencing.priority`, [`super::supersede`]).
//! - It is **planned forward from observed state**, like any change: there
//!   is no reverse DAG. Units still running the restored revision are
//!   already where the rollback goes; they are kept.
//! - It **re-applies the restored revision's stored compile output**: the
//!   stored revision must be in the observed state, and the rollback must
//!   compile to exactly the stored output but for `revision.*` (its pools,
//!   callers, route, works, models, every field) — re-rendered, not
//!   recompiled into something else. A rollback that adds a fallback or
//!   changes routing is not the revision it restores, so it is never
//!   gate-exempt by that revision's key: it is refused.
//! - It **skips the gate if and only if** the verdict key of the restored
//!   revision, computed now ([`crate::gate::key`]), equals the key of the
//!   verdict stored for it. Otherwise it is applied all the same and flagged
//!   `ungated-rollback` to the release owner: an earlier gated state beats a
//!   known regression.

use pact_loader::serving::Catalogue;
use serde_json::Value;

use super::plan::{Options, Realise, plan_with, settings};
use super::{Plan, PlanInput, PlanKind, Status};
use crate::Refusal;
use crate::gate::VerdictKey;
use crate::observed::StoredRevision;

/// `restores:` names a revision the observed state does not store.
pub const NOT_STORED: &str = "serving/a-restore-of-a-revision-not-stored";
/// The rollback's pools are not the restored revision's.
pub const NOT_THE_STORED: &str = "serving/a-restore-that-is-not-the-stored-revision";
/// `restores:` does not read as `<revision>@sha256:<64 hex>`.
pub const DOES_NOT_READ: &str = "serving/a-restore-that-does-not-read";

/// `(revision, lock digest)` of a `restores:` line: `<short or sha256:…>@sha256:<64 hex>`.
pub fn parse(restores: &str) -> Option<(String, String)> {
    let (rev, digest) = restores.trim().rsplit_once('@')?;
    let hex = digest.strip_prefix("sha256:")?;
    let ok = !rev.is_empty() && hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    ok.then(|| (rev.to_string(), digest.to_string()))
}

/// The stored revision `restores:` names: by lock digest, and by label or
/// deployment digest.
pub fn restored<'a>(restores: &str, running: &'a [StoredRevision]) -> Option<&'a StoredRevision> {
    let (rev, digest) = parse(restores)?;
    running
        .iter()
        .find(|r| r.lock.as_deref() == Some(digest.as_str()) && (r.short == rev || r.spec == rev))
}

/// Whether the rollback skips the gate: the key computed now equals the
/// stored verdict's key.
pub fn exempt(key_now: Option<&VerdictKey>, stored: Option<&VerdictKey>) -> bool {
    matches!((key_now, stored), (Some(a), Some(b)) if !a.digest.is_empty() && a.digest == b.digest)
}

fn text(n: &pact_doc::Node) -> Option<String> {
    pact_loader::serving::text_of(n)
}

/// A verdict record's key, as `verdicts/<name>.yaml` writes it.
pub fn key_of(verdict: &pact_doc::Node) -> Option<VerdictKey> {
    let k = verdict.get("key")?;
    let map = |field: &str| {
        k.get(field)
            .and_then(pact_doc::Node::as_map)
            .map(|m| m.iter().filter_map(|(name, e)| Some((name.clone(), text(&e.node)?))).collect())
            .unwrap_or_default()
    };
    Some(VerdictKey {
        revision: k.get("revision").and_then(text)?,
        bound_set: k.get("bound-set").and_then(text)?,
        suites: map("suites"),
        judges: map("judges"),
        digest: k.get("digest").and_then(text)?,
    })
}

/// The key of the verdict the catalogue stores for the revision locked as
/// `lock_digest`: a verdict whose key's revision ends `@<lock digest>` (or
/// is it), the first by name.
pub fn stored_verdict(cat: &Catalogue, lock_digest: &str) -> Option<VerdictKey> {
    let verdicts = cat.verdicts()?;
    let mut names: Vec<&String> = verdicts.keys().collect();
    names.sort();
    names.into_iter().find_map(|n| {
        let key = key_of(&verdicts.get(n.as_str())?.node)?;
        (key.revision == lock_digest || key.revision.ends_with(&format!("@{lock_digest}"))).then_some(key)
    })
}

/// What a rollback is planned from: the plan's input, the verdict key of the
/// restored revision computed now, and the key of its stored verdict.
pub struct RestoreInput<'a> {
    pub plan: PlanInput<'a>,
    pub key_now: Option<&'a VerdictKey>,
    pub stored_key: Option<&'a VerdictKey>,
    pub realise: Option<&'a Realise<'a>>,
}

fn sigs(compiled: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = compiled
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p.get("name")?.as_str()?.to_string(), p.get("sig")?.as_str()?.to_string())))
        .collect();
    out.sort();
    out
}

/// A compile output with what a rollback may differ in left out: its
/// `revision` (spec digest, lock, generation), its `digest`, what was
/// observed, and every `revision.*` field.
pub fn comparable(compiled: &Value) -> Value {
    let mut v = compiled.clone();
    if let Some(m) = v.as_object_mut() {
        for k in ["revision", "digest", "observed"] {
            m.remove(k);
        }
        if let Some(Value::Array(fields)) = m.get_mut("fields") {
            fields.retain(|f| f.get("path").and_then(Value::as_str).is_none_or(|p| !p.starts_with("revision.") && p != "revision"));
        }
    }
    v
}

/// The top-level parts (and fields, by path) in which two compile outputs
/// differ, for a message.
fn differing(ours: &Value, theirs: &Value) -> Vec<String> {
    let (Some(a), Some(b)) = (ours.as_object(), theirs.as_object()) else {
        return vec!["the whole output".to_string()];
    };
    let mut out = std::collections::BTreeSet::new();
    for k in a.keys().chain(b.keys()) {
        if a.get(k) == b.get(k) {
            continue;
        }
        if k == "fields" {
            let paths = |v: Option<&Value>| -> std::collections::BTreeMap<String, Value> {
                v.and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|f| Some((f.get("path")?.as_str()?.to_string(), f.clone())))
                    .collect()
            };
            let (pa, pb) = (paths(a.get(k)), paths(b.get(k)));
            for p in pa.keys().chain(pb.keys()) {
                if pa.get(p) != pb.get(p) {
                    out.insert(p.clone());
                }
            }
        } else {
            out.insert(k.clone());
        }
    }
    out.into_iter().collect()
}

/// The plan of a rollback.
pub fn plan(input: &RestoreInput) -> Plan {
    plan_with_site(input, None, None)
}

/// The plan of a rollback on a site that holds what `site` says (an
/// air-gapped one), its capacity sized by `per_class` (see
/// [`Options::site`], [`Options::per_class`]).
pub fn plan_with_site(input: &RestoreInput, site: Option<&super::airgap::Site>, per_class: Option<&std::collections::BTreeMap<String, f64>>) -> Plan {
    let rd = input.plan.target;
    let s = settings(rd);
    let base = Options {
        realise: input.realise,
        site: site.cloned(),
        per_class: per_class.cloned(),
        ..Options::default()
    };
    let Some(written) = s.restores.clone() else {
        return plan_with(&input.plan, &base);
    };
    let refuse = |r: Refusal| {
        let mut p = plan_with(&input.plan, &base);
        p.kind = PlanKind::Refuse;
        p.status = Status::Refused;
        p.ops.clear();
        p.k = None;
        p.refusals.push(r.on("revision.restores"));
        p
    };
    if parse(&written).is_none() {
        return refuse(Refusal::new(
            DOES_NOT_READ,
            format!("`revision.restores: {written}` does not read as a revision and its lock digest"),
            "`<revision>@sha256:<64 hex digits>`".to_string(),
            String::new(),
            "Write the revision's label (or deployment digest) and its lock digest, as `pact check --lock` wrote them.".to_string(),
        ));
    }
    let Some(stored) = restored(&written, &input.plan.observed.running) else {
        return refuse(Refusal::new(
            NOT_STORED,
            format!("`revision.restores: {written}` names a revision the observed state does not store"),
            "its stored compile output, to re-apply".to_string(),
            format!(
                "the observed state stores {}",
                input.plan.observed.running.iter().map(|r| r.short.as_str()).collect::<Vec<_>>().join(", ")
            ),
            "Add the restored revision's `pact compile` output under `running:` of the observed state (kept for `keeps-previous-for`).".to_string(),
        ));
    };
    let ours = sigs(&rd.to_json());
    let theirs = sigs(&stored.compiled);
    let (whole_ours, whole_theirs) = (comparable(&rd.to_json()), comparable(&stored.compiled));
    if ours == theirs && whole_ours != whole_theirs {
        let differ = differing(&whole_ours, &whole_theirs);
        return refuse(Refusal::new(
            NOT_THE_STORED,
            format!(
                "This rollback is not {}, which it says it restores: it differs in {}",
                stored.short,
                differ.iter().map(|d| format!("`{d}`")).collect::<Vec<_>>().join(", ")
            ),
            "the restored revision's stored compile output, re-applied, differing only in `revision`".to_string(),
            String::new(),
            "Write the rollback as the restored revision's deployment plus `revision.restores`, and nothing else; a change beside it is a revision of its own, and its gate runs.".to_string(),
        ));
    }
    if ours != theirs {
        let differ: Vec<String> = ours
            .iter()
            .filter(|p| !theirs.contains(p))
            .map(|(name, _)| name.clone())
            .chain(theirs.iter().filter(|p| !ours.contains(p)).map(|(name, _)| name.clone()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        return refuse(Refusal::new(
            NOT_THE_STORED,
            format!("This rollback's pools are not those of {}, which it says it restores: {} differ", stored.short, differ.join(", ")),
            "the restored revision's stored pools, re-applied".to_string(),
            String::new(),
            "Write the rollback as the restored revision's deployment plus `revision.restores`, and nothing else.".to_string(),
        ));
    }
    plan_with(
        &input.plan,
        &Options {
            realise: input.realise,
            restored: Some(stored.short.clone()),
            gate_exempt: Some(exempt(input.key_now, input.stored_key)),
            site: site.cloned(),
            per_class: per_class.cloned(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restore_reads_as_a_revision_and_a_lock_digest() {
        let d = format!("sha256:{}", "a".repeat(64));
        assert_eq!(parse(&format!("3f2a9c1b7d4e@{d}")), Some(("3f2a9c1b7d4e".to_string(), d.clone())));
        assert_eq!(parse("3f2a9c1b7d4e"), None);
        assert_eq!(parse(&format!("@{d}")), None);
        assert_eq!(parse(&format!("r12@sha256:{}", "A".repeat(64))), None);
        assert_eq!(parse("r12@sha256:abc"), None);
    }

    /// Mutation, measured: exempting whenever a stored key exists (not
    /// comparing digests) fails the second assertion.
    #[test]
    fn a_rollback_is_exempt_only_when_the_keys_match() {
        let k = |d: &str| VerdictKey {
            digest: d.to_string(),
            ..VerdictKey::default()
        };
        assert!(exempt(Some(&k("sha256:1")), Some(&k("sha256:1"))));
        assert!(!exempt(Some(&k("sha256:1")), Some(&k("sha256:2"))));
        assert!(!exempt(None, Some(&k("sha256:1"))));
        assert!(!exempt(Some(&k("sha256:1")), None));
    }
}
