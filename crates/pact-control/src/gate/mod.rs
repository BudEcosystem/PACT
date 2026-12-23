//! **The eval gate** (docs/101 §7.1, docs/102 §6.11): which gate a change
//! needs, read off `spec/serving-gate.yaml`; the verdict key a run is filed
//! under; whether the catalogue's verdicts cover the change; which bound
//! workspaces hold it, scoped to each; and who cannot vouch.
//!
//! Owner: slice S9. The foundation wrote the types and the stubs; S9 fills
//! the bodies and may add private submodules, and public ones only below
//! the marker at the end of this file.

use std::collections::BTreeMap;

use pact_loader::serving::Catalogue;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Value, json};

use crate::Refusal;
use crate::change::Diff;
use crate::observed::Observed;

/// How much of the bound workspaces' suites a change must pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum GateNeed {
    #[default]
    None,
    Smoke,
    Full,
}

impl GateNeed {
    pub const ALL: [GateNeed; 3] = [GateNeed::None, GateNeed::Smoke, GateNeed::Full];
    pub const WORDS: &'static [&'static str] = &["none", "smoke", "full"];

    pub fn word(self) -> &'static str {
        match self {
            GateNeed::None => "none",
            GateNeed::Smoke => "smoke",
            GateNeed::Full => "full",
        }
    }
}

/// What a verdict is filed under: a change to any part makes it stale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerdictKey {
    /// `<deployment digest>@<lock digest>`.
    pub revision: String,
    /// `sha256:` of the bound-workspace set.
    pub bound_set: String,
    /// Workspace → suite digest.
    pub suites: BTreeMap<String, String>,
    /// Judge model → digest.
    pub judges: BTreeMap<String, String>,
    /// `sha256:` over the above.
    pub digest: String,
}

impl VerdictKey {
    pub fn to_json(&self) -> Value {
        json!({
            "revision": self.revision,
            "bound-set": self.bound_set,
            "suites": self.suites,
            "judges": self.judges,
            "digest": self.digest,
        })
    }
}

/// What the catalogue's verdicts say of the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerdictState {
    NotNeeded,
    Missing,
    Passed,
    Failed { workspaces: Vec<String> },
    Stale { why: String },
}

impl VerdictState {
    pub const WORDS: &'static [&'static str] = &["not-needed", "missing", "passed", "failed", "stale"];

    pub fn word(&self) -> &'static str {
        match self {
            VerdictState::NotNeeded => "not-needed",
            VerdictState::Missing => "missing",
            VerdictState::Passed => "passed",
            VerdictState::Failed { .. } => "failed",
            VerdictState::Stale { .. } => "stale",
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            VerdictState::Failed { workspaces } => {
                let mut w = workspaces.clone();
                w.sort();
                json!({"state": self.word(), "workspaces": w})
            }
            VerdictState::Stale { why } => json!({"state": self.word(), "why": why}),
            _ => json!({"state": self.word()}),
        }
    }
}

/// One workspace a change is held for, scoped: its owner sees its cases,
/// others see only that it is held.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceHold {
    pub workspace: String,
    pub why: String,
    pub failed: Vec<String>,
    /// Whether this is the scoped form others see (`failed` empty).
    pub scoped: bool,
}

/// What the gate decided of one change.
#[derive(Debug, Clone, PartialEq)]
pub struct GateDecision {
    pub need: GateNeed,
    /// Run against built pools before any traffic.
    pub dark: bool,
    /// The trigger rows of `spec/serving-gate.yaml` that matched, by `when`.
    pub reasons: Vec<String>,
    pub key: Option<VerdictKey>,
    /// The workspaces bound to the models the change reaches, sorted.
    pub bound: Vec<String>,
    /// The models reachable before and after, sorted.
    pub reachable_before: Vec<String>,
    pub reachable_after: Vec<String>,
    pub verdict: VerdictState,
    pub held: Vec<WorkspaceHold>,
    /// Workspaces with no suite, or fewer cases than the site's minimum.
    pub cannot_vouch: Vec<String>,
    /// A split that keeps held workspaces on the previous revision.
    pub split: Option<Value>,
    pub refusals: Vec<Refusal>,
}

impl Default for GateDecision {
    fn default() -> Self {
        GateDecision {
            need: GateNeed::None,
            dark: false,
            reasons: Vec::new(),
            key: None,
            bound: Vec::new(),
            reachable_before: Vec::new(),
            reachable_after: Vec::new(),
            verdict: VerdictState::NotNeeded,
            held: Vec::new(),
            cannot_vouch: Vec::new(),
            split: None,
            refusals: Vec::new(),
        }
    }
}

impl GateDecision {
    /// Keys in one order, every list sorted.
    pub fn to_json(&self) -> Value {
        let sorted = |v: &[String]| {
            let mut v = v.to_vec();
            v.sort();
            v
        };
        let mut held: Vec<&WorkspaceHold> = self.held.iter().collect();
        held.sort_by(|a, b| a.workspace.cmp(&b.workspace));
        json!({
            "need": self.need.word(),
            "dark": self.dark,
            "reasons": sorted(&self.reasons),
            "key": self.key.as_ref().map(VerdictKey::to_json),
            "bound": sorted(&self.bound),
            "reachable-before": sorted(&self.reachable_before),
            "reachable-after": sorted(&self.reachable_after),
            "verdict": self.verdict.to_json(),
            "held": held.iter().map(|h| json!({
                "workspace": h.workspace,
                "why": h.why,
                "failed": sorted(&h.failed),
                "scoped": h.scoped,
            })).collect::<Vec<_>>(),
            "cannot-vouch": sorted(&self.cannot_vouch),
            "split": self.split,
            "refusals": crate::change::refusals_json(&self.refusals),
        })
    }
}

/// What the gate reads.
pub struct GateInput<'a> {
    pub cat: &'a Catalogue<'a>,
    pub target: &'a ResolvedDeployment,
    pub lock: &'a Lock,
    pub diff: &'a Diff,
    pub observed: &'a Observed,
    /// The `restores:` of the target revision, for a rollback.
    pub restores: Option<&'a str>,
}

/// The gate a change needs, and what the catalogue's verdicts say of it.
///
/// S9: [`decide::decide`], the report anyone may read (held workspaces named,
/// never their cases); [`decide::report`] is the same decision as one
/// workspace's owner reads it.
pub fn decide(input: &GateInput) -> GateDecision {
    decide::decide(input)
}

/// The verdict key the target revision's run is filed under (S7 reads it
/// for a `restores:`).
///
/// S9: [`decide::key`] — `None` when no workspace is in play; for a
/// `restores:`, the key of the restored revision (its stored
/// `<deployment digest>@<lock digest>`), with the bound set, suites and
/// judges as they are now.
pub fn key(input: &GateInput) -> Option<VerdictKey> {
    decide::key(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_gate_word_is_its_variants_word() {
        assert_eq!(GateNeed::ALL.map(GateNeed::word).to_vec(), GateNeed::WORDS.to_vec());
        assert!(GateNeed::Full > GateNeed::Smoke && GateNeed::Smoke > GateNeed::None, "the heaviest gate wins by order");
    }
}

// ---- S9 submodules ----
pub mod bound;
pub mod decide;
pub mod facts;
pub mod key;
pub mod sides;
pub mod table;
