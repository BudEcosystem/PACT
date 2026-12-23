//! **An unrelated record edit leaves the lock fresh** (docs/102 §8.6, plan
//! §4.1): a lock names what its revision reads, and nothing else. Editing an
//! engine no pool of the deployment runs, a sibling deployment, another
//! model's row in the same `catalog.yaml`, the other cluster, a scorer the
//! deployment does not name, a render target the lock does not cover, or a
//! fixture of a package it pins leaves the
//! lock fresh: the catalogue still checks clean and the deployment compiles
//! to the very bytes it did.
//!
//! The hole: a lock over every file of the catalogue would make every edit
//! anywhere a new revision of every deployment, and "the lock is stale" would
//! stop meaning "what this deployment runs has changed".
//!
//! Mutations, measured (in `lock::inputs`, `crates/pact-loader/src/serving/lock.rs`):
//! - every engine of the catalogue added: `an_engine_no_pool_runs` fails;
//! - the model rows locked as the whole `models:` of `catalog.yaml` (one input,
//!   `catalog.yaml`): `another_models_row_in_the_same_catalogue` fails;
//! - every scorer of the catalogue added: `a_scorer_it_does_not_name` fails;
//! - every cluster added: `the_other_cluster` fails;
//! - every render target added whatever the lock names:
//!   `a_render_target_it_is_not_locked_for` fails.
//!
//! No edit here is of a `description:`, which is in no digest and would leave
//! any lock fresh.

mod serving_support;

use serving_support::*;

/// The worked catalogue, copied, with `deployment` locked, and what it
/// compiles to.
fn locked(deployment: &str) -> (String, Run) {
    let copy = edited_example(&[]);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{deployment}")]);
    assert!(r.ok(), "{}{}", r.stdout, r.stderr);
    let c = compile(format!("{copy}/deployments/{deployment}"));
    assert!(c.ok(), "{}", c.stderr);
    (copy, c)
}

/// Lock `deployment`, apply `edits` (file, from, to), and hold the lock fresh:
/// the catalogue checks clean and the deployment compiles to the same bytes,
/// still locked.
fn fresh_after(deployment: &str, edits: &[(&str, &str, &str)]) {
    let (copy, before) = locked(deployment);
    for (file, from, to) in edits {
        let p = format!("{copy}/{file}");
        let t = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(t.contains(from), "example drifted: {from:?} is not in {file}");
        std::fs::write(&p, t.replacen(from, to, 1)).unwrap();
    }
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    let after = compile(format!("{copy}/deployments/{deployment}"));
    assert!(after.ok(), "{:?} made the lock of {deployment} stale:\n{}", edits, after.stderr);
    assert_eq!(after.json()["revision"]["locked"], true);
    assert_eq!(before.stdout, after.stdout, "{edits:?} changed what {deployment} compiles to");
}

#[test]
fn an_engine_no_pool_runs() {
    fresh_after(
        "chat-b-pd",
        &[(
            "engines/token-engine-a.yaml",
            "build: {version: \"1.4\"}",
            "build: {version: \"1.4.1\"}",
        )],
    );
}

#[test]
fn a_sibling_deployment() {
    fresh_after(
        "chat-b-pd",
        &[(
            "deployments/chat-a/deployment.yaml",
            "together: {at-least: 1, at-most: 4,",
            "together: {at-least: 1, at-most: 5,",
        )],
    );
}

#[test]
fn another_models_row_in_the_same_catalogue() {
    fresh_after(
        "chat-b-pd",
        &[("catalog.yaml", "value: 16 GB", "value: 17 GB")],
    );
}

#[test]
fn the_other_cluster() {
    fresh_after(
        "chat-b-pd",
        &[(
            "clusters/site-b/cluster.yaml",
            "region: region-2",
            "region: region-3",
        )],
    );
}

#[test]
fn a_scorer_it_does_not_name() {
    // `chat-a` chooses by `load` alone (its package's); `kv-transfer-cost`
    // is `pd-split`'s.
    fresh_after(
        "chat-a",
        &[(
            "records/scorers/kv-transfer-cost.yaml",
            "build: {version: \"1.0\"}",
            "build: {version: \"1.1\"}",
        )],
    );
}

#[test]
fn a_fixture_of_a_package_it_pins() {
    fresh_after(
        "chat-b-pd",
        &[(
            "packages/pd-split/2/fixtures/two-pools/deployment.yaml",
            "writers: {at-least: 1, at-most: 8,",
            "writers: {at-least: 1, at-most: 9,",
        )],
    );
}

/// The revision a render of `chat-b-pd` on `targets` labels everything with.
fn rendered(copy: &str, targets: &[&str]) -> String {
    let args: Vec<&str> = targets.iter().flat_map(|t| ["--target", *t]).collect();
    let r = render(format!("{copy}/deployments/chat-b-pd"), &args);
    assert!(r.ok(), "{}", r.stderr);
    r.json()["revision"].as_str().unwrap().to_string()
}

fn edit(copy: &str, file: &str, from: &str, to: &str) {
    let p = format!("{copy}/{file}");
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(t.contains(from), "example drifted: {from:?} is not in {file}");
    std::fs::write(&p, t.replacen(from, to, 1)).unwrap();
}

const LWS: (&str, &str, &str) = ("records/render-targets/lws.yaml", "rollout-coupling: all-workers", "rollout-coupling: per-component");
const DYNAMO: (&str, &str, &str) = ("records/render-targets/dynamo.yaml", "cores: \"4\"", "cores: \"5\"");

#[test]
fn a_render_target_it_is_not_locked_for() {
    let copy = edited_example(&[]);
    let d = format!("{copy}/deployments/chat-b-pd");
    let r = run_in(None, &["check", "--lock", &d, "--target", "dynamo"]);
    assert!(r.ok() && r.stdout.contains(" for dynamo\n"), "{}{}", r.stdout, r.stderr);
    let was = rendered(&copy, &["dynamo"]);
    edit(&copy, LWS.0, LWS.1, LWS.2);
    std::fs::copy(format!("{copy}/records/render-targets/slurm.yaml"), format!("{copy}/records/render-targets/another.yaml")).unwrap();
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    assert_eq!(rendered(&copy, &["dynamo"]), was, "the record of a target it is not rendered on moved its revision");

    // Its own record does, and locked again it covers what it covered.
    edit(&copy, DYNAMO.0, DYNAMO.1, DYNAMO.2);
    assert_refused(&check(&copy), "serving/a-stale-lock");
    let r = run_in(None, &["check", "--lock", &d]);
    assert!(r.ok() && r.stdout.contains(" for dynamo\n"), "{}{}", r.stdout, r.stderr);
    assert_ne!(rendered(&copy, &["dynamo"]), was);

    // On a target outside it nothing is rendered, and the fix covers both.
    let r = render(&d, &["--target", "lws"]);
    assert_eq!((r.code, r.stdout.as_str()), (1, ""), "{}", r.stderr);
    assert_eq!(r.count("cli/a-target-outside-the-lock"), 1, "{}", r.stderr);
    assert!(r.stderr.contains("pact check --lock deployments/chat-b-pd --target dynamo --target lws"), "{}", r.stderr);
    let r = run_in(None, &["check", "--lock", &d, "--target", "nowhere"]);
    assert_eq!((r.code, r.count("cli/no-such-target")), (2, 1), "{}", r.stderr);
}

/// Mutation, measured: `on_targets` handing back an unlocked deployment as it
/// came (`crates/pact-cli/src/serving/mod.rs`) fails it.
#[test]
fn with_no_lock_only_the_targets_rendered_are_in_the_revision() {
    let copy = edited_example(&[]);
    let (one, both) = (rendered(&copy, &["dynamo"]), rendered(&copy, &["dynamo", "lws"]));
    assert_ne!(one, both);
    edit(&copy, LWS.0, LWS.1, LWS.2);
    assert_eq!(rendered(&copy, &["dynamo"]), one);
    assert_ne!(rendered(&copy, &["dynamo", "lws"]), both);
    edit(&copy, DYNAMO.0, DYNAMO.1, DYNAMO.2);
    assert_ne!(rendered(&copy, &["dynamo"]), one);
}
