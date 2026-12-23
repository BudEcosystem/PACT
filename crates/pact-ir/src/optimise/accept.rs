//! Compare-and-swap acceptance (S4; docs/102 §7.5 `accept`, §13 R6).
//!
//! A proposal lands only on the revision it was proposed against. In order:
//!
//! 1. A proposal with no base is refused (`ir/an-accept-without-a-base`):
//!    there is nothing to compare the head with.
//! 2. One the ledger holds back (for its base, patch and load envelope, at
//!    `now`) is proposed again after its back-off.
//! 3. A binding, workspace or record patch is compared with the head first
//!    (its base names the workspace too, for a binding or workspace patch):
//!    a moved head is proposed again; otherwise it is merged by the agent's
//!    owner, or for a record by the platform team — always a person.
//! 4. **Head = base**: the catalogue given must be at the head. A proposal
//!    that may be auto-accepted, every path it writes still `tuned` or `free`
//!    in the head, lands — `Accepted`, with the patched document — when its
//!    gate is `none` or a passing verdict of the catalogue covers the
//!    patched revision at that gate; otherwise its owner merges it. A free
//!    value's margin is predicted again on the head; a patch that brings a
//!    refusal of the IR's invariants is refused.
//! 5. **Head ≠ base**: a three-way merge, only when the base's fields are at
//!    hand ([`super::accept_onto`]), the catalogue given is the head, every
//!    path the patch writes is `tuned` or `free` in the head too, and no path
//!    the head changed since the base overlaps one it writes — `MergedOnto`
//!    the head, gated as in 4. Anything else is proposed again against the
//!    head, saying which paths moved.
//!
//! Nothing is written: the patched document is returned as data.

use pact_control::Tick;
use pact_loader::serving::Catalogue;

use super::compiled::{self, Apply};
use super::fields;
use super::{Evidence, Ledger, MergedBy, Outcome, Proposal, Revision, load_of, targets};
use crate::Refusal;
use crate::ir::{AN_ACCEPT_WITHOUT_A_BASE, Key};
use crate::rewrite::Into;

pub(super) fn accept(proposal: &Proposal, base: Option<&Revision>, head: &Key, evidence: &Evidence, ledger: &Ledger, now: Tick) -> Outcome {
    accept_with(proposal, base, head, evidence, ledger, now, &crate::rewrite::apply)
}

/// Who merges `proposal` when a person must: its row's person, with the
/// workspace or the paths filled in.
fn person(proposal: &Proposal, paths: &[String]) -> MergedBy {
    match targets::target_of(proposal.level, proposal.patch.into) {
        MergedBy::AgentOwner { .. } => MergedBy::AgentOwner { workspace: proposal.patch.target.clone() },
        MergedBy::FieldOwner { .. } => MergedBy::FieldOwner { paths: paths.to_vec() },
        other => other,
    }
}

fn needs_owner(proposal: &Proposal, paths: &[String]) -> Outcome {
    Outcome::NeedsOwner { merged_by: person(proposal, paths), paths: paths.to_vec() }
}

/// Why each path may not land without a person in `rev`: decided neither
/// `tuned` nor `free`, tuned and written outside (or with no) range, or free
/// and predicted — at the catalogue as it stands, by a predictor that reads
/// a path the patch writes — to worsen its promise by more than its margin
/// (or not predicted at all). The margin is held again here, on the
/// revision the patch lands on, never taken from the proposal.
fn structural(rev: &Revision, proposal: &Proposal, paths: &[String], evidence: &Evidence, deployment: &str, apply: Apply) -> Vec<String> {
    let free = paths.iter().any(|p| rev.how(p).as_deref() == Some("free"));
    let margins = free.then(|| {
        let terms = super::propose::terms(&super::Objective::default(), Some(rev));
        super::propose::margins_at(evidence.catalogue, evidence.cat.schema, deployment, &proposal.patch, &terms, apply)
    });
    paths
        .iter()
        .flat_map(|p| fields::blockers(rev, p, fields::written(&proposal.patch.body, p).as_ref(), margins.as_ref().map(|(b, d)| (b, d))))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn accept_with(
    proposal: &Proposal,
    base: Option<&Revision>,
    head: &Key,
    evidence: &Evidence,
    ledger: &Ledger,
    now: Tick,
    apply: Apply,
) -> Outcome {
    if proposal.base.is_empty() {
        return Outcome::Refused(
            Refusal::new(
                AN_ACCEPT_WITHOUT_A_BASE,
                format!("Proposal '{}' names no base revision", proposal.id),
                "the revision the proposal was made against, to compare the head with",
                "no base",
                "Propose it again from the deployment as it stands: a patch lands only by compare-and-swap on its base.",
            )
            .on(proposal.id.clone()),
        );
    }
    let deployment = compiled::deployment_of(&proposal.patch, &proposal.patch.target).to_string();
    let load = load_of(&evidence.cat, &proposal.patch, &deployment);
    if let Some(until) = super::ledger::held_until(ledger, &proposal.base.text(), &proposal.patch.digest, &load, now) {
        return Outcome::ProposeAgain {
            why: format!(
                "the ledger turned this patch down on {} under load '{load}', and holds it back until {until} (now {now})",
                proposal.base.text()
            ),
        };
    }
    let paths = fields::paths(&proposal.patch.body);
    // Compare-and-swap first, whatever the patch is written into: a patch
    // made against a moved head is proposed again, never put to a person as
    // if it were current. A binding or workspace patch's base names the
    // workspace too, and so must the head.
    if proposal.patch.into != Into::Deployment {
        if *head != proposal.base {
            return Outcome::ProposeAgain {
                why: format!("the head is at {}, not at the base {} the proposal was made against; propose again against the head", head.text(), proposal.base.text()),
            };
        }
        return needs_owner(proposal, &paths);
    }
    let stands_checked = compiled::recheck(evidence.catalogue, evidence.cat.schema);
    let Some((hrd, hlock)) = compiled::compile(&stands_checked, &deployment, true) else {
        return Outcome::ProposeAgain { why: format!("deployment '{deployment}' does not compile as the catalogue stands; propose again once it does") };
    };
    let stands = Revision::of(&hrd, Some(&hlock));

    if *head == proposal.base {
        if stands.key != *head {
            return Outcome::ProposeAgain {
                why: format!("the catalogue given is at {}, not at the head {}; accept against the catalogue at the head", stands.key.text(), head.text()),
            };
        }
        if !proposal.auto_accept || !structural(&stands, proposal, &paths, evidence, &deployment, apply).is_empty() {
            return needs_owner(proposal, &paths);
        }
        return land(proposal, evidence, &stands_checked, &hrd, &deployment, &paths, apply, |document, spec| Outcome::Accepted {
            base: head.clone(),
            document,
            spec,
        });
    }

    // The head moved.
    let moved_why = |extra: String| Outcome::ProposeAgain {
        why: format!("the head is at {}, not at the base {} the proposal was made against; {extra}", head.text(), proposal.base.text()),
    };
    let Some(base) = base.filter(|b| b.key == proposal.base) else {
        return moved_why("the base's fields are not at hand to merge against, so propose again against the head".to_string());
    };
    if stands.key != *head {
        return moved_why(format!("the catalogue given is at {}, not at the head, so propose again against the head", stands.key.text()));
    }
    let not_tuned = structural(&stands, proposal, &paths, evidence, &deployment, apply);
    let changed = stands.changed_since(base);
    let mut overlapping: Vec<String> = changed.iter().filter(|c| paths.iter().any(|p| fields::overlaps(c, p))).cloned().collect();
    overlapping.sort();
    overlapping.dedup();
    if !proposal.auto_accept || !not_tuned.is_empty() || !overlapping.is_empty() {
        let mut why = Vec::new();
        if !overlapping.is_empty() {
            why.push(format!("the head changed {} since the base, which the patch writes too", overlapping.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ")));
        }
        why.extend(not_tuned);
        if !proposal.auto_accept && why.is_empty() {
            why.push("a patch its owner merges is not merged onto a moved head".to_string());
        }
        return moved_why(format!("{}; propose again against the head", why.join("; ")));
    }
    land(proposal, evidence, &stands_checked, &hrd, &deployment, &paths, apply, |document, spec| Outcome::MergedOnto {
        head: head.clone(),
        document,
        spec,
    })
}

/// Lay the patch over the catalogue as it stands, check and compile it,
/// and land it when its gate is `none` or covered by a passing verdict;
/// otherwise its owner merges it.
#[allow(clippy::too_many_arguments)]
fn land(
    proposal: &Proposal,
    evidence: &Evidence,
    stands: &pact_loader::serving::Checked,
    hrd: &pact_loader::serving::resolved::ResolvedDeployment,
    deployment: &str,
    paths: &[String],
    apply: Apply,
    done: impl FnOnce(String, String) -> Outcome,
) -> Outcome {
    let patched = match apply(evidence.catalogue, &proposal.patch) {
        Ok(n) => n,
        Err(r) => return Outcome::Refused(r),
    };
    let after = compiled::recheck(&patched, evidence.cat.schema);
    if let Some(first) = compiled::new_errors(stands, &after).into_iter().next() {
        return Outcome::Refused(first);
    }
    let (Some((prd, plock)), Some(document)) = (compiled::compile(&after, deployment, false), compiled::document(&after.authored, deployment)) else {
        return Outcome::ProposeAgain { why: format!("deployment '{deployment}' does not compile with the patch laid over it") };
    };
    // A patch that brings a refusal of the IR's own invariants never lands.
    if let Some(first) = super::evaluate::new_ir_refusals(stands, hrd, &after, &prd, &plock).into_iter().next() {
        return Outcome::Refused(first);
    }
    let changes = compiled::changes(hrd, &prd);
    let cat: Catalogue = after.catalogue();
    let (need, dark) = compiled::gate(compiled::obligation_of(&cat, proposal), hrd, &prd, &changes);
    let gated = need == pact_control::gate::GateNeed::None || compiled::covered(&evidence.cat, &compiled::verdict_revision(&prd, &plock), need, dark);
    if !gated {
        return needs_owner(proposal, paths);
    }
    done(document, prd.digest())
}
