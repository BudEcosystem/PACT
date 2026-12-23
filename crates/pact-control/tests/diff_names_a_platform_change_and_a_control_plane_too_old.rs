//! **The diff names a platform change and a control plane too old for the
//! revision** (docs/102 §8.1 class P, §8.6 the lock's `needs:`, §8.7 rule 13).
//!
//! An engine record edited under a running revision moves that revision's
//! lock input `engines/<e>`, which `spec/serving-change.yaml` lists among
//! the platform's (`platform-inputs:`): the diff says P, names the input and
//! the pools that run that engine, and replaces their units — when the
//! observed state carries the running revision's lock inputs; without them
//! it cannot say, and says nothing of P. A control plane that reads an older
//! `walker-ir` than the target lock `needs:`, or does not say what it reads,
//! refuses the revision (`serving/a-control-plane-older-than-the-revision-needs`).
//!
//! Mutations, measured (in `crates/pact-control/src/change/diff.rs`):
//! skipping the platform loop fails `an_engine_edited_under_a_revision_is_a_platform_change`;
//! not replacing the units of a pool whose platform moved fails the same
//! test; dropping the `lock::unmet` refusals fails
//! `a_control_plane_older_than_the_lock_needs_refuses`.

mod support;

use pact_control::change::diff::{SKEW, diff};
use pact_control::change::{Class, UnitAction};
use support::*;

const ENGINE: &str = "engines/token-engine-b.yaml";

fn compiled(edits: &[(&str, &str, &str)]) -> (pact_loader::serving::resolved::ResolvedDeployment, pact_loader::serving::lock::Lock) {
    let c = checked(&overlay("serving-observed", edits));
    compile(&c, "observed")
}

#[test]
fn an_engine_edited_under_a_revision_is_a_platform_change() {
    let (rd, lock) = compiled(&[]);
    let (target, target_lock) = compiled(&[(ENGINE, "description: A token engine", "description: A token engine, rebuilt,")]);
    assert_ne!(lock.inputs.get("engines/token-engine-b"), target_lock.inputs.get("engines/token-engine-b"));

    let mut o = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    let blind = diff(&target, &target_lock, &o);
    assert!(!blind.classes.contains(&Class::P), "without the running lock's inputs nothing is said of P: {:?}", blind.classes);

    o.locks.insert(lock.short(), lock.inputs.clone());
    let d = diff(&target, &target_lock, &o);
    assert!(d.refusals.is_empty(), "{:#?}", d.refusals);
    let p = d.changes.iter().find(|c| c.class == Class::P).unwrap_or_else(|| panic!("{:#?}", d.changes));
    assert_eq!(p.path, "engines/token-engine-b");
    assert_eq!(p.pools, ["readers", "writers"]);
    assert!(d.classes.contains(&Class::P) && d.classes.contains(&Class::U), "{:?}", d.classes);
    assert!(d.units.iter().filter(|u| u.action == UnitAction::Replace).count() == 2, "{:#?}", d.units);
    assert!(d.units.iter().all(|u| u.action != UnitAction::Replace || u.why.contains("its platform")), "{:#?}", d.units);
}

#[test]
fn a_control_plane_older_than_the_lock_needs_refuses() {
    let (rd, lock) = compiled(&[]);
    let mut o = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    assert!(diff(&rd, &lock, &o).refusals.is_empty());
    o.control_plane.insert("walker-ir".into(), "1".into());
    o.control_plane.remove("reconciler");
    let d = diff(&rd, &lock, &o);
    let said: Vec<(&str, Option<&str>)> = d.refusals.iter().map(|r| (r.rule, r.path.as_deref())).collect();
    assert_eq!(said, [(SKEW, Some("needs.reconciler")), (SKEW, Some("needs.walker-ir"))]);
}
