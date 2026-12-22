//! `plan::recommend`, in memory, over `tests/trees/serving-plan` (plan
//! §4.5): each candidate is composed at the smallest tensor-parallel size
//! whose unit holds the model, every candidate is weighed, and the winner's
//! draft checks clean when laid into the catalogue.
//!
//! `chat-model-x` (28 GB of weights) fits one 80 GB device, and needs two of
//! site B's 24 GB devices.
//!
//! Mutations, measured: trying the layouts largest first fails
//! `each_candidate_is_composed_at_the_smallest_layout_that_fits`; leaving
//! the admission line out of the composition (the engines keep a growing
//! cache) loses every candidate to `serving/admission-with-no-memory-line`
//! and fails `the_winners_draft_checks_in_its_catalogue`.

mod support;

use pact_ir::plan::{PlanRequest, Prefer, read_demands, recommend};
use support::*;

fn request_and_run(prefer: Prefer) -> pact_ir::plan::Recommendation {
    let root = utf8(repo().join("tests/trees/serving-plan"));
    let mut d = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(&root).load(&root, &mut d).expect("the tree loads");
    let text = std::fs::read_to_string(root.join("demand.json")).unwrap();
    let demand = read_demands(&text, "demand.json").unwrap().remove(0);
    let schema = schema();
    let builtin = builtin_models();
    recommend(&PlanRequest {
        catalogue: &node,
        schema: &schema,
        builtin_models: &builtin,
        demand: &demand,
        model: "chat-model-x".to_string(),
        cluster: None,
        prefer,
    })
}

#[test]
fn each_candidate_is_composed_at_the_smallest_layout_that_fits() {
    let rec = request_and_run(Prefer::Cheapest);
    assert!(rec.refusals.is_empty(), "{:?}", rec.refusals);
    for c in rec.considered.iter().filter(|c| !c.cluster.is_empty()) {
        let want = if c.class == "big-80g" { 1 } else { 2 };
        assert_eq!(c.layout.get("tp"), Some(&want), "{} on {}, {}", c.package, c.engine, c.class);
    }
}

#[test]
fn the_winners_draft_checks_in_its_catalogue() {
    for prefer in Prefer::ALL {
        let rec = request_and_run(prefer);
        let won = rec.chosen.expect("something is recommended");
        assert!(rec.considered[won].won);
        assert_eq!(rec.considered.iter().filter(|c| c.won).count(), 1);
        assert!(!rec.binds);
        assert!(rec.refusals.is_empty(), "the finished draft checked: {:?}", rec.refusals);
        let draft = rec.draft.as_deref().unwrap();
        assert!(draft.contains("admits: {memory-under: 0.9}"), "{draft}");
        assert!(draft.contains("the line the fixture 'one-pool@1/alone' was checked with"), "{draft}");
    }
}

/// A cluster with no device class still names each way it could not place.
///
/// Mutation, measured: dropping the "no device class" entry leaves the
/// package and engine unnamed for that cluster and fails this test.
#[test]
fn a_cluster_with_no_device_class_is_named_as_a_loss() {
    let dst = fresh("plan-no-class");
    copy_tree(&repo().join("tests/trees/serving-plan"), &dst);
    let root = utf8(dst);
    std::fs::create_dir_all(root.join("clusters/site-c")).unwrap();
    std::fs::write(
        root.join("clusters/site-c/cluster.yaml"),
        "description: Site C, nothing racked yet.\ndevices: {}\nsharing: [exclusive]\nlevels:\n  node: {contains: []}\nover: [tcp]\n",
    )
    .unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(&root).load(&root, &mut d).expect("the tree loads");
    let text = std::fs::read_to_string(root.join("demand.json")).unwrap();
    let demand = read_demands(&text, "demand.json").unwrap().remove(0);
    let (schema, builtin) = (schema(), builtin_models());
    let rec = recommend(&PlanRequest {
        catalogue: &node,
        schema: &schema,
        builtin_models: &builtin,
        demand: &demand,
        model: "chat-model-x".to_string(),
        cluster: Some("site-c".to_string()),
        prefer: Prefer::Cheapest,
    });
    assert!(rec.refusals.is_empty(), "{:?}", rec.refusals);
    assert_eq!(rec.chosen, None);
    let at_c: Vec<_> = rec.considered.iter().filter(|c| c.cluster == "site-c").collect();
    assert_eq!(at_c.len(), 5, "one-pool and far-split on both engines, two-pools on engine-b: {:#?}", rec.considered);
    assert!(at_c.iter().all(|c| c.because == vec!["'site-c' records no device class to place it on".to_string()]));
}
