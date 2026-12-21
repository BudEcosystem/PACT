//! **A role change is a unit replacement, never routing** (docs/102 §8.1:
//! "A role change is U by default; never R, because a role is `runs`").
//!
//! Two pools can each read prompts and write answers; the front reads and
//! the back writes. A revision that swaps them writes only `runs`. Its diff
//! is a change of topology (T) carried out by replacing both pools' units
//! (U): no class is R, the derived edges are compared (the hand-off now runs
//! back → front), and each unit is replaced.
//!
//! The hole: a role read as a per-request choice inside a pool would be
//! applied as a routing change (R) — a hot reload that sends prompts to
//! engines started to write answers.
//!
//! Mutations, measured (in `crates/pact-control/src/change/`):
//! - `classes.rs` `class_of` without its topology check (so `runs`, bound at
//!   start, reads U by its row): `a_swap_of_runs_is_topology_and_unit_replacement`
//!   fails (no T, no edges compared);
//! - `diff.rs` not adding U for replaced units: the same test fails;
//! - `diff.rs` replacing a unit only for a U-class change, not a T-class
//!   one: units are kept and the same test fails.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::collections::BTreeSet;

use pact_control::change::diff::diff;
use pact_control::change::{Class, UnitAction};
use support::*;

const FILE: &str = "deployments/swap/deployment.yaml";

#[test]
fn a_swap_of_runs_is_topology_and_unit_replacement() {
    let now = checked(&overlay("serving-observed", &[]));
    let (rd, lock) = compile(&now, "swap");
    let swapped = checked(&overlay(
        "serving-observed",
        &[
            (FILE, "runs: [read-prompt]", "runs: [@@]"),
            (FILE, "runs: [write-answer]", "runs: [read-prompt]"),
            (FILE, "runs: [@@]", "runs: [write-answer]"),
        ],
    ));
    let (target, target_lock) = compile(&swapped, "swap");
    let observed = running(&rd, &lock, &[("gpu-80g", 8, 32)]);

    let d = diff(&target, &target_lock, &observed);
    assert!(d.refusals.is_empty(), "{:#?}", d.refusals);
    let paths: Vec<&str> = d.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["pools.back.runs", "pools.front.runs"], "a swap writes runs only");
    assert!(d.changes.iter().all(|c| c.class == Class::T), "{:#?}", d.changes);
    assert_eq!(d.classes, BTreeSet::from([Class::U, Class::T]), "never R");
    assert!(d.topology);
    assert_eq!(d.edges_added, ["swap#edge/cut/pool.back->pool.front/kv"]);
    assert_eq!(d.edges_removed, ["swap#edge/cut/pool.front->pool.back/kv"]);
    let actions: Vec<(&str, UnitAction)> = d.units.iter().map(|u| (u.pool.as_str(), u.action)).collect();
    assert_eq!(actions, [("back", UnitAction::Replace), ("front", UnitAction::Replace)], "{:#?}", d.units);
}
