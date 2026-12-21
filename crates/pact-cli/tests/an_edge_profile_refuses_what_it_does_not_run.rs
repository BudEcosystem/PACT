//! **docs/102 §15 test 34: an edge profile refuses what it does not run**
//! (§6.7 "Site profiles": an edge box refuses `tuned` decisions with no
//! tuner lane, `approximate` changes unless a local suite and judge exist,
//! and multi-pool hand-offs over a transport it lacks).
//!
//! Driven by the profile's fields — `runs:`, `egress:`, `gates-locally:` —
//! never by its name: the same deployment is clean under a profile that runs
//! the piece, and refused under one that does not, whatever either is
//! called.
//!
//! Mutations, measured (each made in `crates/pact-loader/src/serving/profiles.rs`,
//! seen to fail the test named, and undone):
//! - accepting a `tuned` decision on the edge (`tuned_without_a_tuner`
//!   returning at once): `a_tuned_decision_needs_a_profile_that_runs_the_tuner`;
//! - reading the piece from the profile's name instead of its `runs:`:
//!   `a_tuned_decision_needs_a_profile_that_runs_the_tuner`;
//! - an approximate work accepted where the profile does not gate locally:
//!   `an_approximate_work_offline_needs_a_local_gate_and_its_judges`;
//! - the judges not looked for in the bundle's artefacts:
//!   `an_approximate_work_offline_needs_a_local_gate_and_its_judges`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const LACKS: &str = "serving/a-feature-this-profile-lacks";

/// `examples/serving` with `tree` laid over it and `changes` applied (a
/// change whose `from` is empty writes `to` as the file).
fn overlay(tree_name: &str, changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh(tree_name);
    copy_tree(&example(), &dst);
    copy_tree(&tree(tree_name), &dst);
    apply(&dst, changes);
    dst
}

fn apply(dst: &Path, changes: &[(&str, &str, &str)]) {
    for (file, from, to) in changes {
        let p = dst.join(file);
        if from.is_empty() {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, to).unwrap();
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(text.contains(from), "{from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
}

#[test]
fn the_air_gapped_edge_fixture_is_clean() {
    assert_clean(&check_with(&["--deny-warnings"], overlay("serving-airgap", &[])));
}

/// The tuned-package tree, its site running a profile of `runs`, under a
/// name that says nothing of what it runs.
fn tuned_at(runs: &str) -> PathBuf {
    let dst = fresh("tuned-edge");
    copy_tree(&tree("serving-tuned-package"), &dst);
    apply(
        &dst,
        &[
            ("records/profiles/box-17.yaml", "", &format!("description: A site's profile.\nruns: {runs}\n")),
            ("clusters/site-a/cluster.yaml", "over: [rdma, tcp]\n", "over: [rdma, tcp]\nprofile: box-17\n"),
        ],
    );
    dst
}

#[test]
fn a_tuned_decision_needs_a_profile_that_runs_the_tuner() {
    let edge = check(tuned_at("[engine-agent, gateway, walker]"));
    assert_refused(&edge, LACKS);
    assert_eq!(edge.count(LACKS), 1, "{}", edge.stdout);
    assert!(edge.stdout.contains("tunes 'pools.together.settings.requests.at-once'") && edge.stdout.contains("no controller"), "{}", edge.stdout);

    let site = check(tuned_at("[engine-agent, gateway, walker, controller]"));
    assert_eq!(site.count(LACKS), 0, "{}", site.stdout);
}

const FP8: (&str, &str, &str) = (
    "deployments/edge-chat/deployment.yaml",
    "    unit: {devices-per-pod: 1}\n",
    "    unit: {devices-per-pod: 1}\n    precision: {weights: fp8}\n",
);

/// The worked catalogue's `chat-model-a` row also names `edge-chat` under
/// `served-by`: the edge desk is bound to `edge-chat` (the gate's bound set),
/// so its judge must be in the bundle.
const SERVED_HERE: (&str, &str, &str) = (
    "catalog.yaml",
    "        deployment: chat-a\n",
    "        deployment: chat-a\n      - runtime: offline-engine\n        deployment: edge-chat\n",
);

#[test]
fn an_approximate_work_offline_needs_a_local_gate_and_its_judges() {
    // A local gate with its judge in the bundle: an fp8 pool is gated there.
    let gated = check(overlay("serving-airgap", &[SERVED_HERE, FP8]));
    assert_eq!(gated.count(LACKS), 0, "{}", gated.stdout);

    // No local gate, and no way out to one.
    let ungated = check(overlay("serving-airgap", &[FP8, ("records/profiles/air-gapped.yaml", "gates-locally: yes", "gates-locally: no")]));
    assert_refused(&ungated, LACKS);
    assert!(ungated.stdout.contains("answers as 'approximate'") && ungated.stdout.contains("does not gate locally"), "{}", ungated.stdout);

    // A local gate whose judge is no artefact the bundle can hold.
    let no_judge = check(overlay(
        "serving-airgap",
        &[SERVED_HERE, FP8, ("records/artefacts/rank-model-a.yaml", "digest: \"sha256:383046d470fe7abf4018f222141043c267fc38058c1cc169cbc6c634126ccce3\"\n", "")],
    ));
    assert_refused(&no_judge, LACKS);
    assert!(no_judge.stdout.contains("'rank-model-a'"), "{}", no_judge.stdout);
    // A workspace the gate does not bind to the box (no row names it under
    // `served-by`) has no judge the bundle must hold.
    let unbound = check(overlay(
        "serving-airgap",
        &[FP8, ("records/artefacts/rank-model-a.yaml", "digest: \"sha256:383046d470fe7abf4018f222141043c267fc38058c1cc169cbc6c634126ccce3\"\n", "")],
    ));
    assert_eq!(unbound.count(LACKS), 0, "{}", unbound.stdout);

    // With a way out, the gate runs where it runs: nothing to refuse here.
    let online = check(overlay(
        "serving-airgap",
        &[FP8, ("records/profiles/air-gapped.yaml", "egress: none\ngates-locally: yes", "egress: open\ngates-locally: no")],
    ));
    assert_eq!(online.count(LACKS), 0, "{}", online.stdout);
}

#[test]
fn a_hand_off_over_a_transport_the_box_lacks_is_refused_by_the_cluster_rule() {
    // chat-b-pd's prompts and answers hand the cache over RDMA (pd-split@2);
    // the edge box is wired for TCP only.
    let pd = std::fs::read_to_string(example().join("deployments/chat-b-pd/deployment.yaml"))
        .unwrap()
        .replace("cluster: site-a", "cluster: air-box")
        .replace("class: gpu-80g", "class: cpu-box");
    let out = check(overlay("serving-airgap", &[("deployments/edge-pd/deployment.yaml", "", &pd)]));
    assert_refused(&out, "serving/an-engine-that-cannot");
    assert!(out.stdout.contains("travels over 'rdma'") && out.stdout.contains("'air-box'"), "{}", out.stdout);
}
