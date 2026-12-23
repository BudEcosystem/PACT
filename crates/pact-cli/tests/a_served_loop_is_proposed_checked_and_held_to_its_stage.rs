//! A served loop end to end, as the review of phases 5–6 found it wanting
//! (docs/101 §7.4; docs/102 §5.4 (9), §7.5 L0–L1 row; `tests/trees/serving-ir-agent`):
//!
//! - the pushdown opt-in (`served-vote`) proposes a binding patch that
//!   checks once applied: agent, model, the stage's path and the
//!   workspace's digest bound from the match, merged into the agent's own
//!   line (the others kept), and gated by the full suite, dark;
//! - a stage that does not fork, or may call a tool, is never served: the
//!   IR says why and the agent runs its loop;
//! - L0 and L1 ids are the workspace's declared name, never its folder's;
//! - an IR its own invariants refuse proposes nothing that lands alone, and
//!   `pact propose` says what it refuses.
//!
//! Mutations, measured: the rewrite's patch with literal names (as it was)
//! fails the first test's evaluation; `serve_loop` not reading the stage's
//! `forks` or `then:` fails the second; ids from the folder's name fail the
//! third; `propose` not reading `ir.refusals` fails the fourth.

mod serving_support;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use serving_support::{copy_tree, edited_all, fresh, ir, propose, repo, run_in};

const STALE: &str = "sha256:3b0c7a0e9d55f1f2c4e7a8b6d1e0f9a2c3b4d5e6f7a8b9c0d1e2f3a4b5c6d7e8";
const STAGE: &str = "desk@ws#loops.three-tries.steps.attempt";

fn digest_of(desk: &Path) -> String {
    run_in(None, &["demand", &desk.to_string_lossy(), "--json"]).json()["digest"].as_str().unwrap().to_string()
}

fn args(root: &Path, desk: &Path) -> Vec<String> {
    vec!["--workspace".into(), desk.to_string_lossy().into_owned(), "--traces".into(), root.join("desk-run.json").to_string_lossy().into_owned(), "--json".into()]
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

#[test]
fn the_pushdown_opt_in_proposes_a_binding_that_checks_once_applied() {
    // The desk bound with no served loop, and the opt-in's rewrite laid in.
    let root = PathBuf::from(edited_all(
        "serving-ir-agent",
        &[("bindings/desk.yaml", "    served-as:\n      loop: loops.three-tries.steps.attempt\n", "    # not served\n")],
    ));
    let text = std::fs::read_to_string(root.join("bindings/desk.yaml")).unwrap();
    let text: String = text.lines().filter(|l| !l.contains("workspace-digest: ") && !l.contains("deployment: tries-a")).map(|l| format!("{l}\n")).collect();
    std::fs::write(root.join("bindings/desk.yaml"), &text).unwrap();
    std::fs::create_dir_all(root.join("rewrites")).unwrap();
    std::fs::copy(repo().join("tests/trees/serving-pushdown/rewrites/served-vote.yaml"), root.join("rewrites/served-vote.yaml")).unwrap();
    let desk = root.join("desk");
    let run = propose(root.join("deployments/tries-a"), &strs(&args(&root, &desk)));
    assert_eq!(run.code, 0, "{}", run.stderr);
    let out = run.json();
    let p = out["proposals"].as_array().unwrap().iter().find(|p| p["rewrite"] == "served-vote").unwrap_or_else(|| panic!("{out:#}"));
    assert_eq!(p["level"], "L0");
    assert_eq!(p["merged-by"], json!({"by": "agent-owner", "workspace": "desk"}));
    let digest = digest_of(&desk);
    assert_eq!(
        p["patch"]["body"],
        json!({"binds": [{"agent": "solver", "model": "text-model-a", "served-as": {
            "loop": "loops.three-tries.steps.attempt", "workspace-digest": digest, "deployment": "tries-a", "rewrite": "served-vote"}}]}),
        "every name bound from the match: the canonical stage path, never the IR's id"
    );
    let e = &p["evaluation"];
    assert_eq!(e["refusals"], json!([]), "the patched catalogue checks: {e:#}");
    assert_eq!((e["gate"].as_str(), e["dark"].as_bool()), (Some("full"), Some(true)), "a served form is vouched for by the full suite, dark");
    assert_eq!(p["base"]["inputs"], json!(digest), "a binding patch's base names the workspace it was made against");

    // Merged by its owner, as `binds:` is keyed by agent: the solver's line
    // gains `served-as`, the helper's stays. The catalogue checks.
    let served = text.replace(
        "  - agent: solver\n    model: text-model-a\n",
        &format!("  - agent: solver\n    model: text-model-a\n    served-as:\n      loop: loops.three-tries.steps.attempt\n      workspace-digest: \"{digest}\"\n      deployment: tries-a\n      rewrite: served-vote\n"),
    );
    assert_ne!(served, text);
    assert!(served.contains("agent: helper"));
    std::fs::write(root.join("bindings/desk.yaml"), served).unwrap();
    let check = run_in(None, &["check", &root.to_string_lossy()]);
    assert!(check.ok(), "{}{}", check.stdout, check.stderr);
}

/// The agent tree with the binding agreeing against the desk as edited.
fn agreeing(changes: &[(&str, &str, &str)]) -> PathBuf {
    let root = PathBuf::from(edited_all("serving-ir-agent", changes));
    let digest = digest_of(&root.join("desk"));
    let p = root.join("bindings/desk.yaml");
    let text = std::fs::read_to_string(&p).unwrap().replacen(STALE, &digest, 1);
    std::fs::write(p, text).unwrap();
    root
}

fn served_ir(root: &Path, desk: &Path) -> Value {
    ir(root.join("deployments/tries-a"), &strs(&args(root, desk))).json()
}

#[test]
fn a_stage_that_does_not_fork_or_calls_a_tool_is_never_served() {
    for (from, to, rule) in [
        ("    forks: yes\n", "", "serving/a-served-loop-whose-stage-does-not-fork"),
        ("      too-many-times: settle\n", "      too-many-times: settle\n      used-a-tool: attempt\n", "serving/a-served-loop-that-calls-tools"),
    ] {
        let root = agreeing(&[("desk/loops/three-tries.yaml", from, to)]);
        let out = served_ir(&root, &root.join("desk"));
        let rules: Vec<&str> = out["refusals"].as_array().unwrap().iter().filter_map(|r| r["rule"].as_str()).collect();
        assert_eq!(rules, [rule], "{rule}: {}", out["refusals"]);
        assert!(out["lowerings"].as_array().unwrap().iter().all(|l| l["from"] != STAGE), "{rule}: the stage is never lowered");
        let choice = out["choices"].as_array().unwrap().iter().find(|c| c["at"] == STAGE).unwrap();
        assert_eq!(choice["chosen"], 0, "{rule}: the agent runs its loop");
    }
    // The stage as written forks and calls no tool: it is lowered.
    let root = agreeing(&[]);
    let out = served_ir(&root, &root.join("desk"));
    assert!(out["lowerings"].as_array().unwrap().iter().any(|l| l["from"] == STAGE));
}

#[test]
fn the_ir_names_a_workspace_by_its_declared_name_never_its_folder() {
    let root = agreeing(&[]);
    let elsewhere = fresh("desk-main").join("desk-main");
    copy_tree(&root.join("desk"), &elsewhere);
    let a = served_ir(&root, &root.join("desk"));
    let b = served_ir(&root, &elsewhere);
    assert_eq!(a["digest"], b["digest"], "the same workspace, checked out elsewhere, builds the same IR");
    assert!(b["nodes"].as_array().unwrap().iter().any(|n| n["id"] == STAGE));
    assert!(b["lowerings"].as_array().unwrap().iter().any(|l| l["from"] == STAGE), "the binding's `workspace: desk` still matches");
}

#[test]
fn an_ir_its_invariants_refuse_lands_nothing_alone() {
    let root = PathBuf::from(edited_all(
        "serving-ir-agent",
        &[(
            "deployments/tries-a/deployment.yaml",
            "promises:\n",
            "decided:\n  replicas.pools.writers.at-most:\n    how: tuned\n    law: target-track\n    within: [2, 8]\npromises:\n",
        )],
    ));
    std::fs::create_dir_all(root.join("rewrites")).unwrap();
    std::fs::write(
        root.join("rewrites/more-writers.yaml"),
        "description: More writers.\nstatus: released\nmatches: {node: flow.ask, level: L3, kind: attempt}\napplies-when:\n  - {fact: settings.compile.graphs, present: no}\nproduces:\n  into: deployment\n  patch:\n    replicas: {pools: {writers: {at-most: 5}}}\nobligation: exact\n",
    )
    .unwrap();
    let check = run_in(None, &["check", &root.to_string_lossy()]);
    assert!(check.ok(), "{}{}", check.stdout, check.stderr);
    // The binding's served-as was agreed against an older desk: the IR
    // refuses the reference.
    let run = propose(root.join("deployments/tries-a"), &strs(&args(&root, &root.join("desk"))));
    assert_eq!(run.code, 0, "{}", run.stderr);
    let out = run.json();
    let said: Vec<&str> = out["refusals"].as_array().unwrap().iter().filter_map(|r| r["rule"].as_str()).collect();
    assert_eq!(said, ["ir/a-reference-whose-workspace-moved"], "{out:#}");
    let p = out["proposals"].as_array().unwrap().iter().find(|p| p["rewrite"] == "more-writers").unwrap_or_else(|| panic!("{out:#}"));
    assert_eq!(p["auto-accept"], false, "on an IR its invariants refuse, a person merges: {p:#}");
    let head = format!("{}@{}", p["base"]["spec"].as_str().unwrap(), p["base"]["lock"].as_str().unwrap());
    let mut a = args(&root, &root.join("desk"));
    a.extend(["--accept".to_string(), p["id"].as_str().unwrap().to_string(), "--head".to_string(), head]);
    let accepted = propose(root.join("deployments/tries-a"), &strs(&a)).json();
    assert_eq!(accepted["outcome"]["outcome"], "needs-owner", "{accepted:#}");
    // In text, the refusal is said with the proposals.
    let text = propose(root.join("deployments/tries-a"), &strs(&args(&root, &root.join("desk"))[..4]));
    assert!(text.stdout.contains("refused (ir/a-reference-whose-workspace-moved)"), "{}", text.stdout);
}
