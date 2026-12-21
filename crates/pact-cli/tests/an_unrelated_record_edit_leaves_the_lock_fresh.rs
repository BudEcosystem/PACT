//! **An unrelated record edit leaves the lock fresh** (docs/102 §8.6, plan
//! §4.1): a lock names what its revision reads, and nothing else. Editing an
//! engine no pool of the deployment runs, a sibling deployment, another
//! model's row in the same `catalog.yaml`, the other cluster, a scorer the
//! deployment does not name, or a fixture of a package it pins leaves the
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
//! - every cluster added: `the_other_cluster` fails.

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
            "description: A token engine that reads a prompt",
            "description: The first token engine, which reads a prompt",
        )],
    );
}

#[test]
fn a_sibling_deployment() {
    fresh_after(
        "chat-b-pd",
        &[(
            "deployments/chat-a/deployment.yaml",
            "description: chat-model-a on one pool of one device, streaming its answer.",
            "description: chat-model-a on one pool of one device.",
        )],
    );
}

#[test]
fn another_models_row_in_the_same_catalogue() {
    fresh_after(
        "chat-b-pd",
        &[("catalog.yaml", "description: A chat model one device holds.", "description: A chat model that fits on one device.")],
    );
}

#[test]
fn the_other_cluster() {
    fresh_after(
        "chat-b-pd",
        &[(
            "clusters/site-b/cluster.yaml",
            "description: Site B, racks of machines with four devices each.",
            "description: Site B, four devices a machine.",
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
            "Picks the member the cache can be handed to most cheaply.",
            "Picks the cheapest member to hand the cache to.",
        )],
    );
}

#[test]
fn a_fixture_of_a_package_it_pins() {
    fresh_after(
        "chat-b-pd",
        &[(
            "packages/pd-split/2/fixtures/two-pools/deployment.yaml",
            "description: pd-split@2 alone, chat-model-b on two pools of two devices.",
            "description: pd-split@2 on its own.",
        )],
    );
}
