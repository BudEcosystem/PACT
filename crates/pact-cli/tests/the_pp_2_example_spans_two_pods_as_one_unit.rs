//! **The pp-2 example spans two pods as one unit** (docs/101 §4.3, docs/102
//! §4.1).
//!
//! `examples/serving/deployments/chat-pp2` serves a model too large for one
//! machine of site B. It is split four ways inside each machine and into two
//! stages across two machines: `tp: 4` × `pp: 2` over `pods: 2` ×
//! `devices-per-pod: 4`. The two machines are one unit. They fail as one
//! (`fails-as: unit`) and are kept inside one rack (`keep-together: {level:
//! rack, mode: pack}`).
//!
//! What is held: the example checks clean, and it really is the shape it says
//! (read back from `pact show`). Each of its two load-bearing lines draws its
//! own refusal when taken away:
//! - without `keep-together`, nothing keeps the two machines near each other:
//!   `serving/a-unit-across-nodes-with-nothing-keeping-it-together`;
//! - with `tp: 2`, the layout fills four of the unit's eight devices:
//!   `serving/a-layout-that-does-not-fill-its-unit`.
//!
//! The hole, measured before: the worked catalogue had no multi-machine
//! example, so nothing showed that a unit across machines can be written and
//! checked in the catalogue a reader is pointed at.
//!
//! Mutation, measured: write the example's `keep-together` at `level: node`,
//! a level that cannot hold two machines, and `the_pp_2_example_checks_clean`
//! fails — the catalogue is refused under
//! `serving/a-unit-across-nodes-with-nothing-keeping-it-together`
//! ([`kept_together_on_one_machine_is_not_kept_together`] makes that copy).

mod serving_support;

use std::path::PathBuf;

use serde_json::Value;
use serving_support::{Outcome, assert_clean, assert_refused, check, check_with, copy_tree, fresh, pact, repo};

const FILE: &str = "deployments/chat-pp2/deployment.yaml";

fn catalogue() -> PathBuf {
    repo().join("examples/serving")
}

/// The worked catalogue, copied, with the first `from` in chat-pp2 made `to`.
fn edited(from: &str, to: &str) -> Outcome {
    let copy = fresh("serving-pp2");
    copy_tree(&catalogue(), &copy);
    let file = copy.join(FILE);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains(from), "chat-pp2 drifted: {from:?} is not in it");
    std::fs::write(&file, text.replacen(from, to, 1)).unwrap();
    check(&copy)
}

#[test]
fn the_pp_2_example_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], catalogue()));
}

#[test]
fn the_pp_2_example_is_tp_4_by_pp_2_over_two_pods_of_four_kept_together() {
    let out = pact().arg("show").arg(catalogue()).output().expect("pact runs");
    assert!(out.status.success());
    let shown: Value = serde_json::from_slice(&out.stdout).unwrap();
    let d = &shown["deployments"]["chat-pp2"];
    let pools = d["pools"].as_object().expect("chat-pp2 has pools");
    assert_eq!(pools.len(), 1, "one pool: the two machines are one unit, not two pools");
    let pool = pools.values().next().unwrap();
    let unit = &pool["unit"];
    assert_eq!(unit["pods"], 2);
    assert_eq!(unit["devices-per-pod"], 4);
    assert_eq!(unit["parallel"]["tp"], 4);
    assert_eq!(unit["parallel"]["pp"], 2);
    assert_eq!(unit["fails-as"], "unit");
    assert_eq!(pool["runs-on"]["keep-together"]["level"], "rack");
    assert_eq!(pool["runs-on"]["keep-together"]["mode"], "pack");
    assert_eq!(d["cluster"], "site-b");

    // The machines of site B hold four devices, so the unit is two machines.
    let class = pool["runs-on"]["devices"][0]["class"].as_str().unwrap();
    assert_eq!(shown["clusters"]["site-b"]["devices"][class]["per-node"], 4);
}

#[test]
fn without_keep_together_two_machines_are_held_by_nothing() {
    let out = edited("      keep-together: {level: rack, mode: pack}\n", "");
    assert_refused(&out, "serving/a-unit-across-nodes-with-nothing-keeping-it-together");
}

#[test]
fn tp_2_does_not_fill_a_unit_of_eight_devices() {
    let out = edited("parallel: {tp: 4, pp: 2}", "parallel: {tp: 2, pp: 2}");
    assert_refused(&out, "serving/a-layout-that-does-not-fill-its-unit");
}

#[test]
fn kept_together_on_one_machine_is_not_kept_together() {
    let out = edited("keep-together: {level: rack, mode: pack}", "keep-together: {level: node, mode: pack}");
    assert_refused(&out, "serving/a-unit-across-nodes-with-nothing-keeping-it-together");
}
