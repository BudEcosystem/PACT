//! **The diff is taken from observed state** (docs/102 §8.1, §11 finding 6;
//! acceptance 102-14).
//!
//! A rollout of revision N stopped half way: the readers' units still run
//! N−1, the writers' run N, and the count lane has scaled the writers to 3
//! where N said 2. Revision N+1 agrees with N on both pools (both changed
//! the cache block size from N−1's) and raises the writers' floor. The
//! diff of N+1 is taken against what runs, so:
//!
//! - the readers' units, still at N−1, are replaced — though N and N+1 agree
//!   on the readers;
//! - the writers' running count is the 3 the target reports, not N's 2;
//! - the writers' units, whose start-bound fields N and N+1 share, are kept.
//!
//! The hole: a diff of N against N+1 (the previous revision's intent) sees
//! no change on the readers and a count of 2, and leaves units at N−1
//! running a cache layout N+1 does not hand off to.
//!
//! Mutations (docs/102 test 14: "diff revision N against N+1"), each a part
//! of taking the running side from N's intent, measured in
//! `crates/pact-control/src/change/diff.rs`:
//! - `view_of` returning the deployment's majority revision (N) for every
//!   path: `units_still_at_the_revision_before_are_replaced` fails (N's
//!   block size is read for the readers: no change is seen);
//! - each unit compared with N's stored output instead of its own
//!   revision's: `units_still_at_the_revision_before_are_replaced` fails
//!   (the readers' unit is kept);
//! - the running value ignoring `fields[]`: `a_count_is_what_the_target_reports`
//!   fails (running 2).

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::diff::diff;
use pact_control::change::{Class, UnitAction};
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::{ObservedField, ResolvedDeployment};
use serde_json::json;
use support::*;

const FILE: &str = "deployments/observed/deployment.yaml";
const BLOCK: &str = "settings: {cache.block-size: \"16\", cache.layout: paged}";
const BLOCK_32: &str = "settings: {cache.block-size: \"32\", cache.layout: paged}";

/// The `observed` deployment of `tests/trees/serving-observed`, with `edits`.
fn revision(edits: &[(&str, &str)]) -> (ResolvedDeployment, Lock) {
    let changes: Vec<(&str, &str, &str)> = edits.iter().map(|(f, t)| (FILE, *f, *t)).collect();
    let c = checked(&overlay("serving-observed", &changes));
    compile(&c, "observed")
}

struct Case {
    n: (ResolvedDeployment, Lock),
    target: (ResolvedDeployment, Lock),
    observed: pact_control::observed::Observed,
    before: String,
}

/// N−1, N and N+1, and what is observed: readers at N−1, writers at N,
/// scaled to 3 by the count lane.
fn case() -> Case {
    let before = revision(&[]);
    // Both pools' block size, so the hand-off between them still meets.
    let n = revision(&[(BLOCK, BLOCK_32), (BLOCK, BLOCK_32)]);
    let target = revision(&[(BLOCK, BLOCK_32), (BLOCK, BLOCK_32), ("writers: {at-least: 2,", "writers: {at-least: 4,")]);
    let mut o = running(&n.0, &n.1, &[("gpu-80g", 8, 32)]);
    o.running = vec![stored(&before.0, &before.1), stored(&n.0, &n.1)];
    for u in &mut o.slice.units {
        if u.pool.as_deref() == Some("readers") {
            u.revision = Some(before.1.short());
        } else {
            u.replicas = Some(3);
            u.ready = Some(3);
        }
    }
    o.slice.fields = vec![ObservedField {
        path: "replicas.pools.writers.at-least".into(),
        value: json!(3),
        written_by: Some("count-lane".into()),
    }];
    Case {
        before: before.1.short(),
        n,
        target,
        observed: o,
    }
}

#[test]
fn units_still_at_the_revision_before_are_replaced() {
    let c = case();
    let d = diff(&c.target.0, &c.target.1, &c.observed);
    assert!(d.refusals.is_empty(), "{:#?}", d.refusals);
    let readers = d.units.iter().find(|u| u.pool == "readers").unwrap_or_else(|| panic!("{:#?}", d.units));
    assert_eq!(readers.action, UnitAction::Replace, "{:#?}", d.units);
    assert_eq!(readers.at, c.before, "the unit is named at the revision it runs");
    assert!(readers.why.contains("pools.readers.settings.cache.block-size"), "{}", readers.why);
    // The writers' running unit is kept; the raised floor is built beside it
    // at the target (the list is sorted by revision label, so neither is
    // found by its place).
    let writers = d.units.iter().find(|u| u.pool == "writers" && u.at == c.n.1.short()).unwrap_or_else(|| panic!("{:#?}", d.units));
    assert_eq!(writers.action, UnitAction::Keep, "{:#?}", d.units);
    assert!(d.units.iter().all(|u| u.pool != "writers" || u.action != UnitAction::Replace), "{:#?}", d.units);
    assert!(d.classes.contains(&Class::U), "{:?}", d.classes);
    let block = d.changes.iter().find(|c| c.path == "pools.readers.settings.cache.block-size").unwrap();
    assert_eq!((block.running.clone(), block.target.clone()), (Some(json!("16")), Some(json!("32"))));
    assert_eq!(block.pools, ["readers"]);
    assert_eq!(block.class, Class::U);
}

#[test]
fn a_count_is_what_the_target_reports() {
    let c = case();
    let d = diff(&c.target.0, &c.target.1, &c.observed);
    let count = d.changes.iter().find(|c| c.path == "replicas.pools.writers.at-least").unwrap_or_else(|| panic!("{:#?}", d.changes));
    assert_eq!(count.running, Some(json!(3)), "N said 2; the target reports 3");
    assert_eq!(count.target, Some(json!(4)));
    assert_eq!(count.class, Class::C);
    assert!(d.drift.is_empty(), "the count lane's write is PACT's: {:#?}", d.drift);
}

/// The same target against an observation in which every unit already runs
/// N: nothing is replaced. What decides is what runs.
#[test]
fn the_same_target_against_another_observation_replaces_nothing() {
    let c = case();
    let o = running(&c.n.0, &c.n.1, &[("gpu-80g", 8, 32)]);
    let d = diff(&c.target.0, &c.target.1, &o);
    assert!(d.units.iter().all(|u| u.action != UnitAction::Replace), "{:#?}", d.units);
    let build = d.units.iter().find(|u| u.action == UnitAction::Build).unwrap_or_else(|| panic!("{:#?}", d.units));
    assert_eq!((build.pool.as_str(), build.at.as_str()), ("writers", c.target.1.short().as_str()), "the raised floor is built");
    assert!(!d.classes.contains(&Class::U), "{:?}", d.classes);
    assert!(d.changes.iter().all(|c| c.path != "pools.readers.settings.cache.block-size"));
}

/// The diff prints the same bytes whatever order the target listed things in.
#[test]
fn the_diff_prints_one_way() {
    let c = case();
    let mut o = c.observed.clone();
    o.slice.units.reverse();
    o.running.reverse();
    let a = diff(&c.target.0, &c.target.1, &c.observed).to_json();
    let b = diff(&c.target.0, &c.target.1, &o).to_json();
    assert_eq!(a, b);
}
