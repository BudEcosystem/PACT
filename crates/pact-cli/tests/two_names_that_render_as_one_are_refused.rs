//! **Two names that render as one are refused** (plan §3.2; docs/102 §17.11).
//!
//! A target object's name is `dns(<deployment>-<pool>[-<class>])`: lower
//! case, every run of anything but a letter or a digit made one `-`. Two
//! things of a catalogue that come to the same name would render as one
//! object — the second replacing the first when the objects are written or
//! applied, its pool silently gone. The checker refuses them
//! (`serving/two-names-that-render-as-one`), and the Writer refuses a second
//! object of an id or file it already holds (`serving/an-object-written-twice`),
//! so a renderer can never overwrite one in silence.
//!
//! `pact render` checks first, so a catalogue refused here never reaches a
//! renderer; the Writer's guard is held by its own test
//! (`crates/pact-render/src/write.rs`,
//! `a_second_object_of_one_name_is_refused_not_written`).
//!
//! Mutation, measured: the checker's `names` pass removed fails the last
//! three tests.

mod serving_support;

use std::path::Path;

use serving_support::{assert_clean, assert_refused, check, copy_tree, fresh, repo};

const RULE: &str = "serving/two-names-that-render-as-one";

/// A copy of the worked catalogue with the edge-case overlay, and `files`
/// written into it.
fn catalogue(files: &[(&str, &str)]) -> std::path::PathBuf {
    let dst = fresh("names");
    copy_tree(&repo().join("examples/serving"), &dst);
    copy_tree(&repo().join("tests/trees/serving-render-edges"), &dst);
    for (file, text) in files {
        let p = dst.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    dst
}

fn edit(root: &Path, file: &str, from: &str, to: &str) {
    let p = root.join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains(from), "{file} drifted: {from:?}");
    std::fs::write(p, text.replacen(from, to, 1)).unwrap();
}

const TWO_SPELLINGS: &str = "description: two pools whose names differ only in `_` and `-`
cluster: site-a
work:
  read-prompt: {kind: prefill, counted-in: tokens, hands-on-every: request}
  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}
pools:
  read_ers:
    engine: token-engine-b
    can-run: [read-prompt]
    runs: [read-prompt]
    models: [chat-model-b]
    unit: {devices-per-pod: 2, parallel: {tp: 2}}
    runs-on: {devices: [{class: gpu-80g}]}
  read-ers:
    engine: token-engine-b
    can-run: [write-answer]
    runs: [write-answer]
    models: [chat-model-b]
    unit: {devices-per-pod: 2, parallel: {tp: 2}}
    runs-on: {devices: [{class: gpu-80g}]}
hand-offs:
  kv: {from: read_ers, to: read-ers, carries: kv, every: request, over: [rdma, tcp], protocol: kv/connector-a, how: pull, on-failure: fail}
route:
  starts-at: read-prompt
  then:
    - {from: read-prompt, to: write-answer}
  answers-from: write-answer
  api: chat
  admits: {memory-under: 0.9}
replicas:
  pools:
    read_ers: {at-least: 1, at-most: 8, follows: queue-depth}
    read-ers: {at-least: 1, at-most: 16, follows: running-requests}
";

#[test]
fn the_worked_catalogue_and_its_overlay_take_every_name_once() {
    assert_clean(&check(repo().join("examples/serving")));
    let out = check(catalogue(&[]));
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
}

#[test]
fn two_pools_whose_names_differ_only_in_punctuation_are_refused() {
    let root = catalogue(&[("deployments/us/deployment.yaml", TWO_SPELLINGS)]);
    let out = check(&root);
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "one refusal, at the name that sorts second:\n{}", out.stdout);
    assert!(out.stdout.contains("'read_ers'") && out.stdout.contains("'us-read-ers'"), "{}", out.stdout);

}

#[test]
fn a_pool_named_as_another_pools_part_on_one_class_is_refused() {
    let root = catalogue(&[]);
    edit(
        &root,
        "deployments/mixed-pool/deployment.yaml",
        "      alternatives: mix\n",
        "      alternatives: mix\n  together-gpu-80g:\n    engine: token-engine-a\n    models: [chat-model-a]\n    unit: {devices-per-pod: 1, parallel: {tp: 1}}\n    runs-on: {devices: [{class: gpu-80g}]}\n",
    );
    edit(
        &root,
        "deployments/mixed-pool/deployment.yaml",
        "    together: {at-least: 5, at-most: 12, follows: queue-depth}",
        "    together: {at-least: 5, at-most: 12, follows: queue-depth}\n    together-gpu-80g: {at-least: 1, at-most: 2, follows: queue-depth}",
    );
    let out = check(&root);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("the part of pool 'together' on 'gpu-80g'"), "{}", out.stdout);
}

#[test]
fn two_deployments_whose_names_meet_are_refused() {
    let root = catalogue(&[]);
    let chat_a = std::fs::read_to_string(root.join("deployments/chat-a/deployment.yaml")).unwrap();
    let text = chat_a.replace("roles: {together: together}", "roles: {together: a-together}").replace("    together:", "    a-together:").replace("  together:", "  a-together:");
    assert_ne!(text, chat_a);
    std::fs::create_dir_all(root.join("deployments/chat")).unwrap();
    std::fs::write(root.join("deployments/chat/deployment.yaml"), text).unwrap();
    let out = check(&root);
    assert_refused(&out, RULE);
    assert!(
        out.stdout.contains("deployment 'chat'") && out.stdout.contains("deployment 'chat-a'"),
        "the refusal names both deployments:\n{}",
        out.stdout
    );
}
