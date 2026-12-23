//! **The verdict key** (docs/102 §6.11): what a gate run is filed under, and
//! what the catalogue's verdicts say of it.
//!
//! A key is `sha256:` over the canonical form of
//!
//! - `revision` — `<deployment digest>@<lock digest>` of the target (for a
//!   rollback, of the revision it restores, from its stored compile output);
//! - `bound-set` — the digest of the bound workspaces as `(workspace,
//!   digest)` pairs, sorted, each with the `served-as` forms its agents are
//!   bound with when it has any (`bindings::bound_set_digest_of`);
//! - `suites` — each bound workspace's suite digest (`none` for one with no
//!   suite);
//! - `judges` — each judge model's digest: its catalogue row and the
//!   revision of the deployment that serves it.
//!
//! The digest is [`pact_loader::serving::bindings::key_digest`], the one the
//! checker holds every verdict record to.
//!
//! A verdict is **found** when a `verdicts/*.yaml` has the key's digest; it
//! is **stale** when one gated the same revision under a key that differs in
//! another part (each part that differs is named), or ran a lighter gate than
//! the change needs, or ran it with traffic where the change needs it dark;
//! it is **missing** otherwise.
//!
//! Owner: slice S9.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::Catalogue;
use pact_loader::serving::bindings::{self, BindingRecord, VerdictRecord};
use pact_loader::serving::lock;

use super::bound::deployments_of;
use super::{GateNeed, VerdictKey, VerdictState};

/// What a suite is keyed as when the workspace has none.
pub use pact_loader::serving::bindings::NO_SUITE;

/// `<deployment digest>@<lock digest>`.
pub fn revision(spec: &str, lock_digest: &str) -> String {
    format!("{spec}@{lock_digest}")
}

/// The revision a judge's deployment is at: its lock's digest when it is
/// locked, else the digest of the deployment as merged.
fn deployment_revision(cat: &Catalogue, deployment: &str) -> Option<String> {
    let node = cat.deployment(deployment)?;
    Some(lock::read(node).map_or_else(|| pact_doc::digest(node), |l| l.digest))
}

/// One judge's digest: its row, and every deployment that serves it at its
/// revision.
pub fn judge(cat: &Catalogue, model: &str) -> String {
    let row = cat.model(model);
    let served: Vec<String> = row
        .map(deployments_of)
        .unwrap_or_default()
        .into_iter()
        .map(|d| {
            format!(
                "{d}={}",
                deployment_revision(cat, &d).unwrap_or_else(|| "unknown".to_string())
            )
        })
        .collect();
    let served = (!served.is_empty()).then(|| served.join(","));
    bindings::judge_digest(row, served.as_deref())
}

/// The key of `revision` with `bound` the workspaces in play.
pub fn compute(cat: &Catalogue, revision: &str, bound: &[&BindingRecord]) -> VerdictKey {
    // A binding's `served-as` is part of its entry: the served form answers
    // otherwise than the agent's own loop, so a verdict of one never vouches
    // for the other (doc 101 §7.4).
    let entries: Vec<bindings::BoundSetEntry> = bound.iter().map(|b| bindings::bound_set_entry(b)).collect();
    let bound_set = bindings::bound_set_digest_of(&entries);
    let suites: BTreeMap<String, String> = bound
        .iter()
        .map(|b| {
            (
                b.workspace.clone(),
                b.suite
                    .as_ref()
                    .map_or_else(|| NO_SUITE.to_string(), |s| s.digest.clone()),
            )
        })
        .collect();
    let judge_models: BTreeSet<&String> = bound.iter().flat_map(|b| b.judges.iter()).collect();
    let judges: BTreeMap<String, String> = judge_models
        .into_iter()
        .map(|m| (m.clone(), judge(cat, m)))
        .collect();
    let digest = bindings::key_digest(revision, &bound_set, &suites, &judges);
    VerdictKey {
        revision: revision.to_string(),
        bound_set,
        suites,
        judges,
        digest,
    }
}

/// The parts in which a verdict's key differs from `key`, in words.
pub fn differs(key: &VerdictKey, v: &VerdictRecord) -> Vec<String> {
    let mut out = Vec::new();
    if v.revision != key.revision {
        out.push(format!(
            "it gated the revision `{}`, not `{}`",
            v.revision, key.revision
        ));
    }
    let workspaces: BTreeSet<&String> = key.suites.keys().chain(v.suites.keys()).collect();
    for w in workspaces {
        match (v.suites.get(w), key.suites.get(w)) {
            (None, Some(_)) => out.push(format!("`{w}` is bound now and was not when it ran")),
            (Some(_), None) => out.push(format!("`{w}` was bound when it ran and is not now")),
            (Some(a), Some(b)) if a != b => {
                out.push(format!("the suite of `{w}` changed since it ran"))
            }
            _ => {}
        }
    }
    if v.bound_set != key.bound_set && out.iter().all(|o| !o.contains("bound")) {
        out.push("a bound workspace changed since it ran (its bound set differs)".to_string());
    }
    let judges: BTreeSet<&String> = key.judges.keys().chain(v.judges.keys()).collect();
    for j in judges {
        match (v.judges.get(j), key.judges.get(j)) {
            (None, Some(_)) => out.push(format!("the judge `{j}` grades now and did not then")),
            (Some(_), None) => out.push(format!("the judge `{j}` graded then and does not now")),
            (Some(a), Some(b)) if a != b => {
                out.push(format!("the judge `{j}` changed since it ran"))
            }
            _ => {}
        }
    }
    if out.is_empty() && v.digest != key.digest {
        out.push("its key's digest is not the digest of its parts".to_string());
    }
    out
}

/// What the catalogue's verdicts say of `key`, for a change that needs
/// `need` (dark or not), with `vouching` the workspaces whose results count;
/// and the verdict read, when one was.
pub fn find<'v>(
    verdicts: &'v [VerdictRecord],
    key: &VerdictKey,
    need: GateNeed,
    dark: bool,
    vouching: &[String],
) -> (VerdictState, Option<&'v VerdictRecord>) {
    if need == GateNeed::None {
        return (VerdictState::NotNeeded, None);
    }
    // Several runs may be filed under one key (a smoke run, then the full
    // one): one that passes vouches; else one that failed is said, else the
    // first.
    let mut judged: Vec<(VerdictState, &VerdictRecord)> = verdicts
        .iter()
        .filter(|v| v.digest == key.digest)
        .map(|v| (judged(v, need, dark, vouching), v))
        .collect();
    judged.sort_by_key(|(state, _)| match state {
        VerdictState::Passed => 0,
        VerdictState::Failed { .. } => 1,
        _ => 2,
    });
    if let Some((state, v)) = judged.into_iter().next() {
        return (state, Some(v));
    }
    match verdicts.iter().find(|v| v.revision == key.revision) {
        Some(v) => (
            VerdictState::Stale {
                why: format!(
                    "the verdict `{}` was run under another key: {}",
                    v.name,
                    differs(key, v).join("; ")
                ),
            },
            Some(v),
        ),
        None => (VerdictState::Missing, None),
    }
}

/// What one verdict of the key says of a change that needs `need`.
fn judged(v: &VerdictRecord, need: GateNeed, dark: bool, vouching: &[String]) -> VerdictState {
    if need == GateNeed::Full && v.gate != "full" {
        return VerdictState::Stale {
            why: format!(
                "the verdict `{}` ran the `{}` subset, and this change needs the full suite",
                v.name, v.gate
            ),
        };
    }
    if dark && !v.dark {
        return VerdictState::Stale {
            why: format!(
                "the verdict `{}` was run with traffic, and this change must pass before any traffic (dark)",
                v.name
            ),
        };
    }
    let failed: Vec<String> = vouching
        .iter()
        .filter(|w| !v.results.get(*w).is_some_and(|r| r.passed))
        .cloned()
        .collect();
    if failed.is_empty() {
        VerdictState::Passed
    } else {
        VerdictState::Failed { workspaces: failed }
    }
}

/// The verdicts that gated a revision a unit runs now: keyed by its
/// `<deployment digest>@<lock digest>`.
pub fn running_verdicts<'v>(
    verdicts: &'v [VerdictRecord],
    running: &[(String, Option<String>)],
) -> Vec<&'v VerdictRecord> {
    let revisions: BTreeSet<String> = running
        .iter()
        .filter_map(|(spec, lock)| Some(revision(spec, lock.as_deref()?)))
        .collect();
    verdicts
        .iter()
        .filter(|v| revisions.contains(&v.revision))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pact_loader::serving::bindings::{SuiteFact, VerdictResult};

    fn hex(c: char) -> String {
        format!("sha256:{}", c.to_string().repeat(64))
    }

    fn key(suite: char) -> VerdictKey {
        let suites: BTreeMap<String, String> = [("w".to_string(), hex(suite))].into();
        let judges = BTreeMap::new();
        let rev = revision(&hex('1'), &hex('2'));
        let bound_set = hex('3');
        VerdictKey {
            digest: bindings::key_digest(&rev, &bound_set, &suites, &judges),
            revision: rev,
            bound_set,
            suites,
            judges,
        }
    }

    fn verdict(k: &VerdictKey, gate: &str, dark: bool, passed: bool) -> VerdictRecord {
        VerdictRecord {
            name: "v".to_string(),
            revision: k.revision.clone(),
            bound_set: k.bound_set.clone(),
            suites: k.suites.clone(),
            judges: k.judges.clone(),
            digest: k.digest.clone(),
            gate: gate.to_string(),
            dark,
            results: [(
                "w".to_string(),
                VerdictResult {
                    passed,
                    cases_run: Some(6),
                    failed: if passed {
                        vec![]
                    } else {
                        vec!["c1".to_string()]
                    },
                },
            )]
            .into(),
        }
    }

    /// docs/102 test 27 at the level of the key. Mutation measured: finding
    /// a verdict by its revision alone (reusing it after the suite changed)
    /// fails this.
    #[test]
    fn a_verdict_is_found_by_its_whole_key_and_otherwise_is_stale() {
        let w = vec!["w".to_string()];
        let k = key('4');
        let vs = vec![verdict(&k, "full", true, true)];
        assert_eq!(
            find(&vs, &k, GateNeed::Full, true, &w).0,
            VerdictState::Passed
        );
        let changed = key('5');
        match find(&vs, &changed, GateNeed::Full, true, &w).0 {
            VerdictState::Stale { why } => {
                assert!(why.contains("the suite of `w` changed"), "{why}")
            }
            other => panic!("{other:?}"),
        }
        let mut elsewhere = changed.clone();
        elsewhere.revision = revision(&hex('7'), &hex('8'));
        assert_eq!(
            find(&vs, &elsewhere, GateNeed::Full, true, &w).0,
            VerdictState::Missing
        );
        assert_eq!(
            find(&vs, &k, GateNeed::None, true, &w).0,
            VerdictState::NotNeeded
        );
    }

    /// Mutation measured: judging only the first verdict of the key fails
    /// this.
    #[test]
    fn a_passing_full_run_is_found_behind_a_smoke_a_lit_or_a_failed_one() {
        let w = vec!["w".to_string()];
        let k = key('4');
        let vs = vec![
            verdict(&k, "smoke", true, true),
            verdict(&k, "full", false, true),
            verdict(&k, "full", true, false),
            verdict(&k, "full", true, true),
        ];
        assert_eq!(find(&vs, &k, GateNeed::Full, true, &w).0, VerdictState::Passed);
        assert_eq!(
            find(&vs[..3], &k, GateNeed::Full, true, &w).0,
            VerdictState::Failed { workspaces: w.clone() }
        );
    }

    /// Mutation measured: letting a smoke verdict, or one run with traffic,
    /// satisfy a full dark gate fails this.
    #[test]
    fn a_lighter_or_lit_run_does_not_satisfy_a_full_dark_gate() {
        let w = vec!["w".to_string()];
        let k = key('4');
        let smoke = vec![verdict(&k, "smoke", true, true)];
        assert!(matches!(
            find(&smoke, &k, GateNeed::Full, true, &w).0,
            VerdictState::Stale { .. }
        ));
        assert_eq!(
            find(&smoke, &k, GateNeed::Smoke, true, &w).0,
            VerdictState::Passed
        );
        let lit = vec![verdict(&k, "full", false, true)];
        assert!(matches!(
            find(&lit, &k, GateNeed::Full, true, &w).0,
            VerdictState::Stale { .. }
        ));
        assert_eq!(
            find(&lit, &k, GateNeed::Full, false, &w).0,
            VerdictState::Passed
        );
        let failed = vec![verdict(&k, "full", true, false)];
        assert_eq!(
            find(&failed, &k, GateNeed::Full, true, &w).0,
            VerdictState::Failed {
                workspaces: w.clone()
            }
        );
    }

    /// Mutation measured: keying the suites by the bound set alone (leaving a
    /// workspace with no suite out) fails this.
    #[test]
    fn a_workspace_with_no_suite_is_keyed_as_having_none() {
        let b = |suite: Option<&str>| BindingRecord {
            name: "w".to_string(),
            workspace: "w".to_string(),
            digest: Some(hex('1')),
            binds: Vec::new(),
            suite: suite.map(|d| SuiteFact {
                digest: d.to_string(),
                cases: 1,
                must_pass: None,
            }),
            judges: Vec::new(),
        };
        let root =
            pact_doc::parse_yaml("version: 1\n", camino::Utf8Path::new("catalog.yaml")).unwrap();
        let schema = pact_schema::Schema::default();
        let cat = Catalogue::new(&root, &schema);
        let none = b(None);
        let some = b(Some(&hex('9')));
        let k0 = compute(&cat, "r", &[&none]);
        let k1 = compute(&cat, "r", &[&some]);
        assert_eq!(k0.suites["w"], NO_SUITE);
        assert_ne!(k0.digest, k1.digest);
        assert_eq!(
            k1.digest,
            bindings::key_digest(&k1.revision, &k1.bound_set, &k1.suites, &k1.judges)
        );
    }
}
