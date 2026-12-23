//! **L5 and L6 are observed, never authored** (docs/102 §7.1 rows L5–L6;
//! plan §4.7).
//!
//! `pact ir --profile P --describe F` builds a deployment's L5 nodes (the
//! model as its engine computed it: the row's facts, what the engine said of
//! itself, the profile's layers, blocks and experts) and L6 nodes (the graphs
//! it captured with the batch sizes it ran at, and its kernels), every one of
//! status `observed`, those the profile gave naming it by its content
//! (`observed:profile:sha256:…`, never its file). The L4 unit lowers to L5 and
//! L5 to L6, exactly; the graphs node says which setting asked for it
//! (`keyed-to`: the L4 unit holding it, a node of the IR, and its name). Without a profile
//! there is no L6 node at all: nothing is ever written by hand at L5 or L6 —
//! no schema field describes a kernel or a captured graph, and a deployment
//! that writes one is refused. A profile of another engine or build is
//! refused (`ir/a-profile-of-another-engine`) and its pool gets no L5 or L6.
//!
//! Needs slice S1's `pact ir` (its L4 unit nodes for the L4 → L5 lowering);
//! the rest is held by `crates/pact-ir/tests/compute_l5_and_l6_from_the_model_row_and_a_profile.rs`.
//!
//! Mutation, measured: giving the L6 nodes the status `declared` fails
//! `a_profile_gives_l5_and_l6_their_observed_status`; reading the profile's
//! pools without holding their engine to the pool's fails
//! `a_profile_of_another_engine_is_refused_and_gives_nothing`.

mod serving_support;

use std::path::{Path, PathBuf};

use serde_json::Value;
use serving_support::*;

const TREE: &str = "serving-step-loop";

fn laid() -> PathBuf {
    let dst = fresh(TREE);
    copy_tree(&example(), &dst);
    copy_tree(&tree(TREE), &dst);
    dst
}

fn arg(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `pact ir` of `afd-one` with `extra` arguments, as JSON.
fn ir_of(root: &Path, extra: &[&str]) -> (Run, Value) {
    let mut args: Vec<&str> = vec!["--json"];
    args.extend_from_slice(extra);
    let run = ir(root.join("deployments/afd-one"), &args);
    let json = if run.stdout.trim().is_empty() { Value::Null } else { run.json() };
    (run, json)
}

fn nodes_at<'a>(ir: &'a Value, level: &str) -> Vec<&'a Value> {
    ir["nodes"].as_array().into_iter().flatten().filter(|n| n["level"] == level).collect()
}

fn node<'a>(ir: &'a Value, id: &str) -> &'a Value {
    ir["nodes"].as_array().into_iter().flatten().find(|n| n["id"] == id).unwrap_or_else(|| panic!("no node {id}"))
}

#[test]
fn a_profile_gives_l5_and_l6_their_observed_status() {
    let root = laid();
    let profile = arg(&root.join(".profiles/afd-one.yaml"));
    let describe = arg(&root.join(".profiles/servers.describe.json"));
    let (run, ir) = ir_of(&root, &["--profile", &profile, "--describe", &describe]);
    assert!(run.ok(), "{}", run.stderr);
    let l5 = nodes_at(&ir, "L5");
    let l6 = nodes_at(&ir, "L6");
    assert_eq!(l5.len(), 2, "one per pool's model: {l5:?}");
    assert_eq!(l6.len(), 3, "the graphs and two kernels: {l6:?}");
    assert!(l5.iter().chain(&l6).all(|n| n["status"] == "observed"));
    let servers = node(&ir, "afd-one#pool/servers/model/moe-model-a");
    assert_eq!(servers["attrs"]["facts"]["routed-experts"], "64", "from the model row");
    assert_eq!(servers["attrs"]["observed"]["layers"], 32, "from the profile");
    assert_eq!(servers["attrs"]["observed"]["experts"]["routed"], 64);
    assert_eq!(servers["attrs"]["described"]["engine"], "step-engine@2.1", "from describe");
    let named = servers["provenance"]["observed"].as_str().unwrap();
    assert!(named.starts_with("observed:profile:sha256:"), "named by its content: {named}");
    assert!(!named.contains(&profile), "never by the file it was read from");
    // The readers pool was not profiled: its L5 node has the row's facts and
    // nothing observed.
    let readers = node(&ir, "afd-one#pool/readers/model/moe-model-a");
    assert!(readers["attrs"].get("observed").is_none());
    assert!(readers["provenance"]["observed"].is_null());
    let graphs = node(&ir, "afd-one#pool/servers/graphs");
    assert_eq!(graphs["attrs"]["observed"]["graphs"]["largest"], 8);
    assert_eq!(graphs["attrs"]["observed"]["batch-sizes"]["p99"], 22.0);
    let keyed = &graphs["attrs"]["keyed-to"]["compile.capture-sizes"];
    assert_eq!(keyed["unit"], "afd-one#pool/servers/unit", "keyed to the L4 node holding the setting that asked for it");
    assert_eq!(keyed["setting"], "compile.capture-sizes");
    node(&ir, keyed["unit"].as_str().unwrap());
    assert!(node(&ir, "afd-one#pool/servers/unit")["attrs"]["settings"].get("compile.capture-sizes").is_some(), "a setting of that unit");
    assert!(node(&ir, "afd-one#pool/servers/kernel/k-0")["attrs"]["observed"]["share"].is_number());
}

#[test]
fn the_unit_lowers_to_its_model_and_its_model_to_what_ran() {
    let root = laid();
    let profile = arg(&root.join(".profiles/afd-one.yaml"));
    let (run, ir) = ir_of(&root, &["--profile", &profile]);
    assert!(run.ok(), "{}", run.stderr);
    let lowerings: Vec<&Value> = ir["lowerings"].as_array().unwrap().iter().collect();
    let from = |id: &str| lowerings.iter().find(|l| l["from"] == id).copied().unwrap_or_else(|| panic!("no lowering from {id}"));
    let unit = from("afd-one#pool/servers/unit");
    assert_eq!(unit["to"], serde_json::json!(["afd-one#pool/servers/model/moe-model-a"]));
    assert_eq!(unit["obligation"], "exact");
    let model = from("afd-one#pool/servers/model/moe-model-a");
    assert_eq!(
        model["to"],
        serde_json::json!(["afd-one#pool/servers/graphs", "afd-one#pool/servers/kernel/k-0", "afd-one#pool/servers/kernel/k-1"])
    );
    assert_eq!(model["obligation"], "exact");
}

#[test]
fn without_a_profile_nothing_is_at_l6() {
    let root = laid();
    let (run, ir) = ir_of(&root, &[]);
    assert!(run.ok(), "{}", run.stderr);
    assert!(nodes_at(&ir, "L6").is_empty());
    assert_eq!(nodes_at(&ir, "L5").len(), 2, "the model rows still give L5");
    assert!(nodes_at(&ir, "L5").iter().all(|n| n["attrs"].get("observed").is_none()));
}

#[test]
fn a_profile_of_another_engine_is_refused_and_gives_nothing() {
    let root = laid();
    let p = root.join(".profiles/afd-one.yaml");
    let text = std::fs::read_to_string(&p).unwrap();
    for (from, to) in [("engine: step-engine", "engine: token-engine-b"), ("build: \"2.1\"", "build: \"2.2\"")] {
        let other = root.join(".profiles/other.yaml");
        std::fs::write(&other, text.replacen(from, to, 1)).unwrap();
        let (run, ir) = ir_of(&root, &["--profile", &arg(&other)]);
        assert_eq!(run.code, 1, "{to}: {}", run.stderr);
        assert_eq!(run.count("ir/a-profile-of-another-engine"), 1, "{to}: {}", run.stderr);
        assert!(nodes_at(&ir, "L6").is_empty(), "{to}");
        assert!(ir["nodes"].as_array().unwrap().iter().all(|n| n["id"] != "afd-one#pool/servers/model/moe-model-a"), "{to}: no L5 for the pool");
    }
}

/// No field of the schema describes a kernel, a captured graph or the batch
/// sizes an engine ran at; a pool that writes one is refused as a field the
/// schema does not have.
#[test]
fn nothing_at_l5_or_l6_is_a_field_anyone_writes() {
    let schema = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    for field in ["kernels:", "captured:", "batch-sizes:", "graphs:", "layers:"] {
        assert!(
            !schema.lines().any(|l| l.trim_start() == field && l.starts_with("      ") && !l.starts_with("        ")),
            "spec/schema.yaml has a field '{field}'"
        );
    }
    let root = laid();
    let file = root.join("deployments/afd-one/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("    settings:\n", "    kernels: [{name: k-0, share: 0.4}]\n    settings:\n", 1)).unwrap();
    let out = check(&root);
    assert!(!out.ok, "{}", out.stdout);
    assert!(out.told.iter().any(|(s, r)| s == "error" && r.starts_with("schema/")), "{}", out.stdout);
}
