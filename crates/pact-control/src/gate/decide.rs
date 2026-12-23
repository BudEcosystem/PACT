//! **The gate's decision** (docs/101 §7.1, docs/102 §6.11, §8.2): which gate
//! a change needs, whom it binds, the key its run is filed under, what the
//! verdicts say, who holds it and why — in a report scoped to whoever reads
//! it.
//!
//! In order:
//!
//! 1. **Facts** of the change ([`super::facts`]), read from every running
//!    revision's stored compile output and the target's, and from the diff;
//!    `newly-bound-or-suite-changed` when a bound workspace is not covered by
//!    a passing verdict of a revision units run now (newly bound, its suite
//!    changed, or never gated). Something changed and no fact holds:
//!    `counts-or-placement-only`.
//! 2. **Need**: the heaviest gate the matched rows of
//!    `spec/serving-gate.yaml` ask for ([`super::table`]).
//! 3. **Bound set** ([`super::bound`]): direct and through a fallback. A
//!    workspace the target's `revision.splits-traffic` (`by: workspace`)
//!    gives a share of 0 stays on the previous revision: it is out of play,
//!    named in the reasons, not in the key. No workspace in play: nothing to
//!    run, so no gate (the reasons say so).
//! 4. **Cannot vouch**: a workspace in play with no suite, or fewer cases
//!    than the site's profile's `min-suite-cases` (else the table's
//!    `minimum-cases`), never passes by having nothing to fail: it holds the
//!    change, with one message in agent terms.
//! 5. **The judge is outside the change**: a workspace in play graded only
//!    by models this deployment serves, or that a deployment whose callers
//!    may fall back to it serves ([`bound::moved_by`]), refuses the change
//!    (`serving/a-change-that-judges-itself`); a second judge served
//!    outside that closure lets it through.
//! 6. **Key and verdict** ([`super::key`](mod@super::key)): passed, failed (per workspace),
//!    stale (which part), or missing.
//! 7. **Holds** per workspace. A workspace whose calls reach the change
//!    through a fallback, or that the change gives a new fallback, says
//!    `serving/a-fallback-the-evals-never-saw`. **Reports are scoped**: the
//!    report of [`decide`] names each held workspace as held and no case; the
//!    report of [`report`] for one workspace gives that workspace its own
//!    failed cases and the recommendation, and the others still only
//!    `held`. The recommendation is the previous revision, or a
//!    `splits-traffic: {by: workspace}` that keeps every held workspace on it
//!    while the others move ([`GateDecision::split`]).
//!
//! Owner: slice S9.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::bindings::{self, VerdictRecord};
use serde_json::{Value, json};

use super::bound::{self, Bound, Via};
use super::facts::{self, Found};
use super::key as keyed;
use super::sides::Side;
use super::table::{Fact, Table};
use super::{GateDecision, GateInput, GateNeed, VerdictKey, VerdictState, WorkspaceHold};
use crate::Refusal;

/// A change whose bound workspaces are graded only by a model it moves.
pub const JUDGES_ITSELF: &str = "serving/a-change-that-judges-itself";
/// A workspace whose calls could reach a fallback no verdict covers.
pub const FALLBACK_UNSEEN: &str = "serving/a-fallback-the-evals-never-saw";

/// What a workspace that cannot vouch is told, in its agent's terms.
pub const CANNOT_VOUCH: &str =
    "your agent is served by a model that may change answers; add `must-pass:` to take part";

/// What every other reader is told of a held workspace.
pub const HELD: &str = "held";

/// The gate a change needs, and what the catalogue's verdicts say of it, in
/// the report anyone may read: held workspaces are named, never their cases.
pub fn decide(input: &GateInput) -> GateDecision {
    decide_as(input, None)
}

/// The same decision in the report `workspace`'s owner reads: its own failed
/// cases and what is recommended; every other workspace only `held`.
pub fn report(input: &GateInput, workspace: &str) -> GateDecision {
    decide_as(input, Some(workspace))
}

/// The key the target revision's run is filed under, or `None` when no
/// workspace is in play (nothing to run). For a rollback (`restores:`), the
/// key of the revision it restores, read from its stored compile output.
pub fn key(input: &GateInput) -> Option<VerdictKey> {
    let revision = revision_of(input)?;
    let bound = bound::bound(input.cat, &input.target.deployment);
    let out = out_of_play(input);
    let in_play: Vec<&bindings::BindingRecord> = bound
        .iter()
        .filter(|b| !out.contains(b.workspace()))
        .map(|b| &b.record)
        .collect();
    (!in_play.is_empty()).then(|| keyed::compute(input.cat, &revision, &in_play))
}

/// The revision a run of this change is filed under.
fn revision_of(input: &GateInput) -> Option<String> {
    match input.restores {
        Some(r) => {
            let (_, digest) = r.trim().rsplit_once('@')?;
            let stored = input
                .observed
                .running
                .iter()
                .find(|s| s.lock.as_deref() == Some(digest))?;
            Some(keyed::revision(&stored.spec, digest))
        }
        None => Some(keyed::revision(
            &input.target.revision.spec,
            &input.lock.digest,
        )),
    }
}

/// The workspaces the target's `revision.splits-traffic` (`by: workspace`)
/// keeps wholly on the previous revision (a share of 0).
fn out_of_play(input: &GateInput) -> BTreeSet<String> {
    let field = |path: &str| input.target.field(path).map(|f| f.value.clone());
    let by = field("revision.splits-traffic.by");
    if by.as_ref().and_then(Value::as_str) != Some("workspace") {
        return BTreeSet::new();
    }
    let prefix = "revision.splits-traffic.shares.";
    let mut out: BTreeSet<String> = input
        .target
        .fields
        .iter()
        .filter_map(|f| Some((f.path.strip_prefix(prefix)?.to_string(), f.value.as_f64()?)))
        .filter(|(_, share)| *share == 0.0)
        .map(|(w, _)| w)
        .collect();
    if let Some(Value::Object(m)) = field("revision.splits-traffic.shares") {
        out.extend(
            m.iter()
                .filter(|(_, v)| v.as_f64() == Some(0.0))
                .map(|(w, _)| w.clone()),
        );
    }
    out
}

/// The fewest cases a suite needs to vouch here: the site profile's
/// `min-suite-cases`, else the table's `minimum-cases`.
fn minimum_cases(input: &GateInput, table: &Table) -> u64 {
    input
        .target
        .cluster
        .profile
        .as_ref()
        .and_then(|p| input.cat.records("profiles", &p.name))
        .and_then(|r| r.get("min-suite-cases"))
        .and_then(pact_loader::serving::text_of)
        .and_then(|m| m.parse().ok())
        .unwrap_or(table.minimum_cases)
}

/// Whether some verdict of a revision units run now has `b` passing under
/// its suite as it is now.
fn covered(b: &Bound, running: &[&VerdictRecord]) -> bool {
    let suite_now = b
        .record
        .suite
        .as_ref()
        .map_or(keyed::NO_SUITE, |s| s.digest.as_str());
    running.iter().any(|v| {
        v.suites.get(&b.record.workspace).map(String::as_str) == Some(suite_now)
            && v.results.get(&b.record.workspace).is_some_and(|r| r.passed)
    })
}

fn decide_as(input: &GateInput, viewer: Option<&str>) -> GateDecision {
    let table = Table::compiled();
    let before: Vec<Side> = input
        .observed
        .running
        .iter()
        .map(|r| Side::of(&r.compiled, &r.short))
        .collect();
    let after = Side::of(&input.target.to_json(), &input.lock.short());
    let mut found: Vec<Found> = facts::facts(&before, &after, input.diff);

    let bound = bound::bound(input.cat, &input.target.deployment);
    let out = out_of_play(input);
    let in_play: Vec<&Bound> = bound
        .iter()
        .filter(|b| !out.contains(b.workspace()))
        .collect();
    let verdicts = bindings::verdicts(input.cat);
    let running: Vec<(String, Option<String>)> = input
        .observed
        .running
        .iter()
        .map(|r| (r.spec.clone(), r.lock.clone()))
        .collect();
    let running_verdicts = keyed::running_verdicts(&verdicts, &running);
    let uncovered: Vec<&str> = in_play
        .iter()
        .filter(|b| !covered(b, &running_verdicts))
        .map(|b| b.workspace())
        .collect();
    if !uncovered.is_empty() && input.restores.is_none() {
        found.push(Found {
            fact: Fact::NewlyBoundOrSuiteChanged,
            why: format!(
                "no passing verdict of the revision running covers {} as bound now (newly bound, its suite changed, or never gated)",
                uncovered.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", ")
            ),
        });
    }
    if found.is_empty() && facts::anything_changed(&before, &after, input.diff) {
        found.push(Found {
            fact: Fact::CountsOrPlacementOnly,
            why: table
                .row(Fact::CountsOrPlacementOnly)
                .map(|r| r.says.clone())
                .unwrap_or_default(),
        });
    }
    found.sort();
    found.dedup();
    let facts_set: BTreeSet<Fact> = found.iter().map(|f| f.fact).collect();
    let (mut need, mut dark, _) = table.need(&facts_set);
    let mut reasons: Vec<String> = found
        .iter()
        .map(|f| format!("{}: {}", f.fact.word(), f.why))
        .collect();
    for w in &out {
        if bound.iter().any(|b| b.workspace() == w) {
            reasons.push(format!("`{w}` stays on the previous revision (`splits-traffic` by workspace gives it a share of 0), so its suite is not run"));
        }
    }

    let mut decision = GateDecision {
        bound: bound.iter().map(|b| b.workspace().to_string()).collect(),
        reachable_before: before
            .iter()
            .flat_map(Side::reachable)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        reachable_after: after.reachable().into_iter().collect(),
        key: key(input),
        ..GateDecision::default()
    };
    if in_play.is_empty() {
        if need != GateNeed::None {
            reasons.push(format!(
                "no workspace is bound to what `{}` serves, so there is no suite to run and no gate",
                input.target.deployment
            ));
        }
        need = GateNeed::None;
        dark = false;
    }
    decision.need = need;
    decision.dark = dark;
    decision.reasons = reasons;
    if need == GateNeed::None {
        return decision;
    }

    // Cannot vouch.
    let min = minimum_cases(input, &table);
    let cannot: BTreeSet<String> = in_play
        .iter()
        .filter(|b| b.record.suite.as_ref().is_none_or(|s| s.cases < min))
        .map(|b| b.workspace().to_string())
        .collect();
    decision.cannot_vouch = cannot.iter().cloned().collect();

    // The judge is outside the change: not served by it, nor by a
    // deployment whose callers may fall back to what it serves.
    let moved = bound::moved_by(input.cat, &input.target.deployment);
    for b in &in_play {
        let judges = &b.record.judges;
        if !judges.is_empty() && judges.iter().all(|j| moved.contains(j)) {
            decision.refusals.push(
                Refusal::new(
                    JUDGES_ITSELF,
                    format!(
                        "The suite of `{}` is graded by {}, which `{}` serves, and this change moves `{}`'s revision: the change would judge itself.",
                        b.workspace(),
                        judges.iter().map(|j| format!("`{j}`")).collect::<Vec<_>>().join(", "),
                        input.target.deployment,
                        input.target.deployment
                    ),
                    "a judge pinned to a revision outside the change".to_string(),
                    format!(
                        "every judge of `{}` is served by `{}`, or by a deployment whose callers may fall back to it",
                        b.workspace(),
                        input.target.deployment
                    ),
                    format!(
                        "Name a second judge under `judges:` of `bindings/{}.yaml` that another deployment serves, or grade with a model this change does not move.",
                        b.record.name
                    ),
                )
                .on(format!("bindings/{}.yaml", b.record.name)),
            );
        }
    }

    // Key and verdict.
    let vouching: Vec<String> = in_play
        .iter()
        .map(|b| b.workspace().to_string())
        .filter(|w| !cannot.contains(w))
        .collect();
    let (state, verdict) = match &decision.key {
        Some(k) => {
            let (s, v) = keyed::find(&verdicts, k, need, dark, &vouching);
            (s, v.cloned())
        }
        None => (VerdictState::Missing, None),
    };
    decision.verdict = state.clone();

    // Holds.
    let added: BTreeSet<String> = {
        let was: BTreeSet<String> = before.iter().flat_map(Side::fallback_models).collect();
        after.fallback_models().difference(&was).cloned().collect()
    };
    let previous = input
        .observed
        .running
        .iter()
        .map(|r| r.short.clone())
        .collect::<BTreeSet<_>>();
    let previous = if previous.is_empty() {
        "the revision running".to_string()
    } else {
        previous.into_iter().collect::<Vec<_>>().join(", ")
    };
    let mut held: BTreeMap<String, WorkspaceHold> = BTreeMap::new();
    for w in &cannot {
        held.insert(
            w.clone(),
            WorkspaceHold {
                workspace: w.clone(),
                why: CANNOT_VOUCH.to_string(),
                failed: Vec::new(),
                scoped: false,
            },
        );
    }
    let waiting: Vec<&str> = match &state {
        VerdictState::Passed | VerdictState::NotNeeded => Vec::new(),
        VerdictState::Failed { workspaces } => workspaces.iter().map(String::as_str).collect(),
        VerdictState::Missing | VerdictState::Stale { .. } => {
            vouching.iter().map(String::as_str).collect()
        }
    };
    for w in waiting {
        let Some(b) = in_play.iter().find(|b| b.workspace() == w) else {
            continue;
        };
        let fallback = fallback_words(b, &added);
        let own = viewer == Some(w);
        let (why, failed) = match (&state, own) {
            (VerdictState::Failed { .. }, true) => {
                let r = verdict.as_ref().and_then(|v| v.results.get(w));
                let failed = r.map(|r| r.failed.clone()).unwrap_or_default();
                let run = r.and_then(|r| r.cases_run).map_or_else(String::new, |n| {
                    format!(" ({} of {n} cases failed)", failed.len())
                });
                (
                    format!(
                        "its suite failed on this revision{run}{fallback}; recommended: keep it on {previous}, or split traffic by workspace (`splits-traffic: {{by: workspace, shares: {{{w}: 0}}}}`) so the others may move"
                    ),
                    failed,
                )
            }
            (VerdictState::Failed { .. }, false) => (HELD.to_string(), Vec::new()),
            _ => (
                format!("{HELD}: its suite has not passed on this revision{fallback}"),
                Vec::new(),
            ),
        };
        held.insert(
            w.to_string(),
            WorkspaceHold {
                workspace: w.to_string(),
                scoped: !own,
                why,
                failed,
            },
        );
    }
    decision.held = held.into_values().collect();
    for b in &in_play {
        if decision.held.iter().any(|h| h.workspace == b.workspace())
            && (b.through_fallback() || !added.is_empty())
        {
            decision.reasons.push(format!(
                "{FALLBACK_UNSEEN}: {}",
                fallback_words(b, &added).trim_start_matches("; ")
            ));
        }
    }

    // A split that keeps every held workspace on the previous revision.
    let moving: Vec<&str> = in_play
        .iter()
        .map(|b| b.workspace())
        .filter(|w| !decision.held.iter().any(|h| h.workspace == *w))
        .collect();
    if !decision.held.is_empty() && !moving.is_empty() {
        let mut shares = serde_json::Map::new();
        for b in &in_play {
            let w = b.workspace();
            shares.insert(
                w.to_string(),
                json!(if moving.contains(&w) { 1 } else { 0 }),
            );
        }
        decision.split = Some(json!({"by": "workspace", "shares": shares}));
    }
    decision
}

/// What a fallback adds to a hold's reason: the workspace's calls reach the
/// change through one, or the change gives its callers one.
fn fallback_words(b: &Bound, added: &BTreeSet<String>) -> String {
    match &b.via {
        Via::Fallback {
            deployment,
            models,
            to,
        } => format!(
            "; its agents are bound to {} on `{deployment}`, whose callers may fall back to {}, which this change serves, and no verdict covers it there (`{FALLBACK_UNSEEN}`)",
            models
                .iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", "),
            to.iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Via::Served(_) if !added.is_empty() => format!(
            "; its calls may now fall back to {}, which no verdict covers (`{FALLBACK_UNSEEN}`)",
            added
                .iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Via::Served(_) => String::new(),
    }
}
