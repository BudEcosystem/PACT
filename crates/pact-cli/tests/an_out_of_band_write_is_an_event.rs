//! **An out-of-band write is an event** (docs/102 §8.6, §10; acceptance
//! 102-30).
//!
//! A person edits a setting on the target by hand: the readers' cache
//! layout reads `flat` where the revision running stored `paged`. The diff
//! reports a drift event in the family `settings`, handled by the
//! deployment's `on-drift:` (else the family's default, `revert`):
//!
//! - `revert`: the diff carries the change that writes `paged` back;
//! - `adopt-as-proposal`: no change undoes it and the target revision does
//!   not take it; the value is printed as a proposed revision patch;
//! - `alert-only`: reported and left.
//!
//! A write by one of PACT's lanes (the count lane, within its bounds) is
//! not drift.
//!
//! Mutation (docs/102 test 30: "let C5 adopt a manual edit silently"),
//! measured: in `crates/pact-control/src/change/drift.rs`, `events`
//! returning nothing (the observed value taken as what runs, no event)
//! fails the first three tests; `is_pacts` reading an unattributed writer
//! as PACT's fails `a_write_nobody_signed_is_drift_too`.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::OnDrift;
use pact_control::change::diff::diff;
use pact_control::change::drift::proposal;
use pact_control::observed::Observed;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::{ObservedField, ResolvedDeployment};
use serde_json::json;
use support::*;

const FILE: &str = "deployments/observed/deployment.yaml";
const LAYOUT: &str = "pools.readers.settings.cache.layout";

fn revision(edits: &[(&str, &str)]) -> (ResolvedDeployment, Lock) {
    let changes: Vec<(&str, &str, &str)> = edits.iter().map(|(f, t)| (FILE, *f, *t)).collect();
    let c = checked(&overlay("serving-observed", &changes));
    compile(&c, "observed")
}

/// Revision N running, with a hand edit of the readers' layout and a count
/// the count lane wrote.
fn edited(n: &(ResolvedDeployment, Lock)) -> Observed {
    let mut o = running(&n.0, &n.1, &[("gpu-80g", 8, 32)]);
    o.slice.fields = vec![
        ObservedField {
            path: LAYOUT.into(),
            value: json!("flat"),
            written_by: Some("someone".into()),
        },
        ObservedField {
            path: "replicas.pools.writers.at-least".into(),
            value: json!(3),
            written_by: Some("count-lane".into()),
        },
    ];
    o
}

#[test]
fn a_hand_edit_is_reverted_by_default() {
    let n = revision(&[]);
    let d = diff(&n.0, &n.1, &edited(&n));
    assert_eq!(d.drift.len(), 1, "{:#?}", d.drift);
    let e = &d.drift[0];
    assert_eq!((e.path.as_str(), e.family.as_str(), e.on_drift), (LAYOUT, "settings", OnDrift::Revert));
    assert_eq!((e.stored.clone(), e.observed.clone()), (json!("paged"), json!("flat")));
    assert_eq!(e.written_by.as_deref(), Some("someone"));
    let back = d.changes.iter().find(|c| c.path == LAYOUT).unwrap_or_else(|| panic!("{:#?}", d.changes));
    assert_eq!((back.running.clone(), back.target.clone()), (Some(json!("flat")), Some(json!("paged"))));
    assert_eq!(proposal(&d.drift), None);
}

#[test]
fn an_adopted_edit_is_a_proposal_never_a_change() {
    let n = revision(&[]);
    let target = revision(&[("revision:\n", "on-drift: {settings: adopt-as-proposal}\nrevision:\n")]);
    let d = diff(&target.0, &target.1, &edited(&n));
    assert!(d.refusals.is_empty(), "{:#?}", d.refusals);
    assert_eq!(d.drift.iter().map(|e| e.on_drift).collect::<Vec<_>>(), [OnDrift::AdoptAsProposal]);
    assert!(d.changes.iter().all(|c| c.path != LAYOUT), "neither reverted nor taken: {:#?}", d.changes);
    assert_eq!(target.0.field(LAYOUT).map(|f| f.value.clone()), Some(json!("paged")), "the target revision is unchanged");
    assert_eq!(proposal(&d.drift), Some(json!({LAYOUT: "flat"})));
}

#[test]
fn an_alerted_edit_is_reported_and_left() {
    let n = revision(&[]);
    let target = revision(&[("revision:\n", "on-drift: {settings: alert-only}\nrevision:\n")]);
    let d = diff(&target.0, &target.1, &edited(&n));
    assert_eq!(d.drift.iter().map(|e| e.on_drift).collect::<Vec<_>>(), [OnDrift::AlertOnly]);
    assert!(d.changes.iter().all(|c| c.path != LAYOUT), "{:#?}", d.changes);
    assert_eq!(proposal(&d.drift), None);
}

/// A value the target holds without saying who wrote it is nobody's: drift.
#[test]
fn a_write_nobody_signed_is_drift_too() {
    let n = revision(&[]);
    let mut o = edited(&n);
    o.slice.fields[0].written_by = None;
    let d = diff(&n.0, &n.1, &o);
    assert_eq!(d.drift.iter().map(|e| (e.path.as_str(), e.written_by.clone())).collect::<Vec<_>>(), [(LAYOUT, None)]);
}
