//! **One `served-by:` line, one deployment, one place for its region**
//! (docs/101 §8.1, acceptance 18; R61).
//!
//! A host's catalogue joins a model row to the way it is served with
//! `served-by.deployment`. The deployment runs on a cluster, and the cluster's
//! record says which region it is in. A `region:` written on the same line is
//! that fact a second time, free to disagree with the first — and the
//! `data-stays-in:` check of every workflow reads the line, not the cluster.
//! So the line may name a deployment or a region, never both
//! (`loader/two-regions-for-one-deployment`). A `deployment:` that names no
//! deployment is the schema's own `names: deployments`
//! (`schema/no-such-name`); no Rust says it.
//!
//! The hole, measured before: `rows::check` was empty, and
//! `serving-rows` with `region: region-a` added beside `deployment:
//! chat-one` printed `OK — … loaded cleanly` and exited 0.
//!
//! Mutation, measured: make `rows::regions` return at its first line and
//! `a_region_beside_a_deployment_is_refused_once` fails (the check passes).
//! Deleting `names: deployments` from `served-by.deployment` in
//! `spec/schema.yaml` would leave
//! `a_deployment_that_names_nothing_is_refused_by_name` with nothing said
//! about `chat-pdd` (the attribute is the schema's; not run here).

mod serving_support;

use serving_support::{assert_clean, assert_refused, check_with, edited};

const TREE: &str = "serving-rows";
const TWO_REGIONS: &str = "loader/two-regions-for-one-deployment";

#[test]
fn the_rows_tree_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], serving_support::tree(TREE)));
}

#[test]
fn a_region_beside_a_deployment_is_refused_once() {
    let path = edited(
        TREE,
        "catalog.yaml",
        "        deployment: chat-one\n",
        "        deployment: chat-one\n        region: region-a\n",
    );
    let said = check_with(&[], &path);
    assert_refused(&said, TWO_REGIONS);
    assert_eq!(said.count(TWO_REGIONS), 1, "{}", said.stdout);
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
    // The fix names the cluster whose record says where it runs.
    assert!(said.stdout.contains("clusters/site-a/cluster.yaml"), "{}", said.stdout);
}

#[test]
fn two_lines_on_two_clusters_in_two_regions_are_allowed() {
    // `chat-model-a` is served by chat-one at site A (region-a) and by
    // chat-b at site B (region-b): two lines, each with one place for its
    // region. The clean tree is the case; this holds it to having both.
    let catalogue =
        std::fs::read_to_string(serving_support::tree(TREE).join("catalog.yaml")).unwrap();
    assert!(catalogue.contains("deployment: chat-one") && catalogue.contains("deployment: chat-b"));
    for (cluster, region) in [("site-a", "region-a"), ("site-b", "region-b")] {
        let record = std::fs::read_to_string(
            serving_support::tree(TREE).join(format!("clusters/{cluster}/cluster.yaml")),
        )
        .unwrap();
        assert!(record.contains(&format!("region: {region}")), "{cluster}");
    }
    assert_clean(&check_with(&[], serving_support::tree(TREE)));
}

#[test]
fn a_region_on_a_line_with_no_deployment_is_not_this_rule() {
    // A runtime this host does not describe still says where it serves.
    let path = edited(
        TREE,
        "catalog.yaml",
        "        deployment: chat-b\n",
        "        region: region-b\n",
    );
    assert_clean(&check_with(&[], &path));
}

#[test]
fn a_deployment_that_names_nothing_is_refused_by_name() {
    let path = edited(TREE, "catalog.yaml", "deployment: chat-pd", "deployment: chat-pdd");
    let said = check_with(&[], &path);
    assert_refused(&said, "schema/no-such-name");
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
    assert!(said.stdout.contains("'chat-pdd'"), "{}", said.stdout);
}

/// A `deployment:` that names a cluster is told where that name really is —
/// in the catalogue's words. The shipped sentence said "this workspace has
/// that under `clusters:`" of a host's catalogue.
///
/// Mutation, measured: make `pact-schema`'s `elsewhere::find` say
/// `"workspace"` for every tree and this test fails.
#[test]
fn a_cluster_named_as_a_deployment_is_told_so_in_the_catalogues_words() {
    let path = edited(TREE, "catalog.yaml", "deployment: chat-one", "deployment: site-a");
    let said = check_with(&[], &path);
    assert_refused(&said, "schema/no-such-name");
    assert!(
        said.stdout.contains("this catalogue has that under `clusters:`"),
        "{}",
        said.stdout
    );
    assert!(!said.stdout.contains("workspace"), "{}", said.stdout);
}

// A row's `served-by:` line is held to the deployment it names: one of the
// deployment's own pools loads the model, and `runtime:` is that pool's
// engine (`serving/a-served-by-line-its-deployment-does-not-bear-out`).
// Moving a deployment to another engine, or pointing a row at a deployment
// that never loads it, loaded clean before.
//
// Mutation, measured: make `rows::served_by` return at once and the three
// refusals below fail.

const NOT_BORNE_OUT: &str = "serving/a-served-by-line-its-deployment-does-not-bear-out";

#[test]
fn a_row_pointing_at_a_deployment_that_does_not_load_it_is_refused() {
    let out = serving_support::check(serving_support::edited_example(&[(
        "catalog.yaml",
        "        deployment: chat-b-pd\n",
        "        deployment: chat-a\n",
    )]));
    assert_refused(&out, NOT_BORNE_OUT);
    assert!(out.stdout.contains("'chat-a' does not load 'chat-model-b'"), "{}", out.stdout);
}

#[test]
fn a_deployment_whose_pool_stops_loading_the_row_s_model_is_refused() {
    let out = serving_support::check(serving_support::edited_example(&[(
        "deployments/chat-a/deployment.yaml",
        "    models: [chat-model-a]\n",
        "    models: [chat-model-b]\n",
    )]));
    assert_refused(&out, NOT_BORNE_OUT);
}

#[test]
fn a_runtime_that_is_not_the_pool_s_engine_is_refused_with_the_engine() {
    let out = serving_support::check(serving_support::edited_example(&[(
        "catalog.yaml",
        "      - runtime: token-engine-a\n        deployment: chat-a\n",
        "      - runtime: image-engine\n        deployment: chat-a\n",
    )]));
    assert_refused(&out, NOT_BORNE_OUT);
    assert!(out.stdout.contains("Write `runtime: token-engine-a`"), "{}", out.stdout);
}

#[test]
fn every_row_of_the_worked_catalogue_is_borne_out() {
    assert_clean(&check_with(&["--deny-warnings"], serving_support::example()));
}
