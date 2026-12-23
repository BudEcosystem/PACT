//! **What a deployment writes reaches the engine, on every target that starts
//! it** (docs/102 §4.5, §9.3): the readers of its answers, the number format it
//! makes of its weights, the tiers it keeps state in, the adapters it loads, a
//! setting's own file — each as the engine record says, or said not to be.
//!
//! Every assertion is on what `pact render` prints for `examples/serving` or
//! one changed copy of it.

mod render_support;
mod serving_support;

use std::path::Path;

use render_support::{Said, render, targets};
use serde_json::Value;
use serving_support::{compile as compile_run, edited, edited_example, example};

const ENGINE_A: &str = "engines/token-engine-a.yaml";
const CHAT_A: &str = "deployments/chat-a/deployment.yaml";

fn said(root: &str, deployment: &str, target: &str) -> Said {
    render(Path::new(root), deployment, &[target]).target(target).clone()
}

/// The first object of `kind` in `s`.
fn manifest<'a>(s: &'a Said, kind: &str) -> &'a Value {
    &s.objects.iter().find(|o| o["kind"] == kind).unwrap_or_else(|| panic!("no {kind}: {:#?}", s.refusals))["body"]["manifest"]
}

/// The arguments the engine starts with, as one line.
fn args(s: &Said) -> String {
    let list = manifest(s, "Deployment")["spec"]["template"]["spec"]["containers"][0]["args"].as_array().unwrap().clone();
    list.iter().map(|a| a.as_str().unwrap()).collect::<Vec<_>>().join(" ")
}

fn why<'a>(s: &'a Said, path: &str) -> Option<&'a str> {
    s.unrendered.iter().find(|(p, _)| p == path).map(|(_, w)| w.as_str())
}

/// Readers of answers and a number format reach the launch, and are read.
#[test]
fn readers_and_formats_are_arguments_of_the_launch() {
    let root = example();
    let root = root.to_str().unwrap();
    let chat = said(root, "chat-a", "kubernetes");
    assert!(args(&chat).ends_with("--tool-calls json --reasoning think-tags"), "{}", args(&chat));
    assert!(chat.reads.iter().any(|r| r == "pools.together.speaks.tool-calls"), "{:?}", chat.reads);
    let picture = said(root, "picture", "kubernetes");
    assert!(args(&picture).contains("--type q8_0"), "{}", args(&picture));
}

/// Weights held in a format the engine is told of no way are never left to
/// its default: the render is refused, naming the field.
#[test]
fn a_number_format_with_no_arguments_is_refused() {
    let root = edited_example(&[("engines/image-engine.yaml", "    arguments: [--type, q8_0]\n", "")]);
    for target in ["lws", "aibrix", "slurm", "bare-metal", "kubernetes"] {
        assert!(said(&root, "picture", target).refuses("pools.painters.precision.weights"), "{target}");
    }
}

/// An engine that says no arguments for a reader is not said to be given it.
#[test]
fn a_reader_with_no_arguments_is_said_not_to_be_written() {
    let root = edited_example(&[(ENGINE_A, ", arguments: [--reasoning, think-tags]", "")]);
    let chat = said(&root, "chat-a", "kubernetes");
    assert!(!args(&chat).contains("think-tags"));
    let field = "pools.together.speaks.reasoning";
    assert!(!chat.reads.iter().any(|r| r == field), "{:?}", chat.reads);
    assert!(why(&chat, field).is_some_and(|w| w.contains("no `arguments:`")), "{:?}", chat.unrendered);
}

/// Tiers beyond the device, each in the unit the engine reads.
#[test]
fn tiers_reach_the_pool_that_keeps_the_state() {
    let s = said(example().to_str().unwrap(), "chat-b-pd", "kubernetes");
    let all = s.objects_text();
    for wanted in [r#""--host-cache-gib","256""#, r#""--disk-cache-gb","2000""#, r#""--shared-cache","cluster-kv""#] {
        assert_eq!(all.matches(wanted).count(), 1, "{wanted} on the one pool that is home: {all}");
    }
}

/// An adapter loaded at the start, by its name and its model. The engine of
/// this tree is the one that lists what a pool of adapters needs.
#[test]
fn an_adapter_is_loaded_as_the_engine_starts() {
    let root = edited("serving-agent", "engines/agent-engine.yaml", "kind: released\n", "kind: released\nlaunch: {leader: [serve], loads-adapter: [--adapter, adapter.name, adapter.model]}\n");
    let r = compile_run(format!("{root}/deployments/assist"));
    assert!(r.ok(), "{}", r.stderr);
    let engine = &r.json()["pools"][0]["engine"];
    let adds = engine["adds"].as_array().unwrap_or_else(|| panic!("{engine:#}"));
    let loaded: Vec<&Value> = adds.iter().filter(|a| a["arguments"][0] == "--adapter").collect();
    assert_eq!(loaded.len(), 2, "one per adapter: {adds:#?}");
    assert!(loaded.iter().all(|a| a["given"]["adapter.name"].is_string() && a["given"]["adapter.model"].is_string()), "{loaded:#?}");
}

/// A setting an engine reads from a file is in that file, and the file is where
/// the engine looks for it, on every target that starts a member.
#[test]
fn a_file_setting_is_written_on_every_target() {
    let root = edited_example(&[(
        ENGINE_A,
        "    name: --max-running-requests\n    into: flag\n",
        "    name: max-running\n    into: file\n    in: /etc/engine/config.yaml\n    path: scheduler.max-running\n",
    )]);
    for target in targets(Path::new(&root)).iter().filter(|t| *t != "llm-d") {
        let s = said(&root, "chat-a", target);
        assert!(s.refusals.is_empty(), "{target}: {:#?}", s.refusals);
        let all = s.objects_text();
        assert!(all.contains("max-running") && all.contains("128"), "{target} loses the setting: {all}");
        assert!(all.contains("/etc/engine"), "{target} says no place for the file: {all}");
        assert!(s.reads.iter().any(|r| r == "pools.together.settings.batch.max-running"), "{target}");
    }
}

/// A share of a device is asked for as the class says the system takes it.
#[test]
fn a_share_of_a_device_is_asked_for_by_the_systems_name() {
    let s = said(example().to_str().unwrap(), "picture", "kubernetes");
    let limits = &manifest(&s, "Deployment")["spec"]["template"]["spec"]["containers"][0]["resources"]["limits"];
    assert_eq!(limits["example.com/accelerator-memory"], "38146", "half of 80 GB, in MiB: {limits}");
    // A class that names nothing for a share: whole devices, and said so.
    let root = edited_example(&[(
        "clusters/site-a/cluster.yaml",
        "      kubernetes: {share-memory-as: example.com/accelerator-memory, share-memory-in: MiB}\n",
        "      kubernetes: {runtime-class: accelerated}\n",
    )]);
    let s = said(&root, "picture", "kubernetes");
    assert_eq!(manifest(&s, "Deployment")["spec"]["template"]["spec"]["runtimeClassName"], "accelerated");
    assert!(why(&s, "pools.painters.runs-on.devices").is_some_and(|w| w.contains("on-system")), "{:?}", s.unrendered);
}

/// A site's secret is named, never written, on Kubernetes; a target with no
/// way to name one refuses.
#[test]
fn a_secret_is_named_and_never_written() {
    let root = edited_example(&[(ENGINE_A, "env:\n", "env:\n  ENGINE_KEY: \"secret:engine/key\"\n")]);
    let s = said(&root, "chat-a", "kubernetes");
    let env = manifest(&s, "Deployment")["spec"]["template"]["spec"]["containers"][0]["env"].clone();
    let key = env.as_array().unwrap().iter().find(|e| e["name"] == "ENGINE_KEY").unwrap();
    assert_eq!(key["valueFrom"]["secretKeyRef"], serde_json::json!({"name": "engine", "key": "key"}));
    assert!(!said(&root, "chat-a", "bare-metal").refusals.is_empty(), "a text target has nowhere to name a secret");
}

/// On a machine of the site's own, a variable that asks where the process is
/// reached holds the address, since nothing fills one in inside that file.
///
/// Mutation, measured: leaving the reference as the record writes it fails it.
#[test]
fn a_variable_asking_for_an_address_holds_it_on_a_machine() {
    let root = edited_example(&[(ENGINE_A, "env:\n", "env:\n  ENGINE_ADDRESS: \"var:own-address\"\n")]);
    let all = said(&root, "chat-a", "bare-metal").objects_text();
    assert!(all.contains("ENGINE_ADDRESS=10.0.0."), "{all}");
}

/// Counts something else sets are left out of every object that has a place
/// for them, and said to be.
#[test]
fn counts_set_outside_are_not_written() {
    let root = edited_example(&[(CHAT_A, "replicas:\n", "replicas:\n  counted-by: outside\n")]);
    let s = said(&root, "chat-a", "kubernetes");
    assert!(manifest(&s, "Deployment")["spec"].get("replicas").is_none());
    assert!(why(&s, "replicas.pools.together.at-least").is_some(), "{:?}", s.unrendered);
}

/// The render says which version of its shape it is in.
#[test]
fn a_render_says_the_version_of_its_shape() {
    assert_eq!(render(&example(), "chat-a", &["kubernetes"]).json["format"], pact_render::contract::RENDER_FORMAT);
}
