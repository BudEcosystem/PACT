//! What the review of phases 5–6 found of the IR's identity (docs/102 §7,
//! §7.2), each now held:
//!
//! - one key names one IR: render targets, the observed state, a profile
//!   and a workspace each move the key's `inputs`, never only the digest
//!   under the same key — so `--into` caches each IR under its own name;
//! - the IR never depends on where a file was read from: the same profile
//!   from two folders builds the same IR;
//! - a node's signature is its own declared content: a description, or what
//!   a target said of a unit (`restarts`), moves no signature;
//! - the observed slice is O nodes, one per (unit, role, revision), each
//!   observing its declared unit, never folded into the unit;
//! - a plugin op's IR is read by `pact propose` (the catalogue registers its
//!   namespace, at its `ops-version:`);
//! - a measurement is attached to the revision it was taken on only: a
//!   changed revision is not `measured`;
//! - a hand-off inside a pool is pinned to that pool's unit.
//!
//! Mutations, measured: a key without `inputs` (as it was) fails the first
//! test (`ir/a-cached-ir-that-is-not-its-key` on the second `--into`); the
//! profile named by its path fails the second; signing `observed.*` and
//! `spec` fails the third; a measurement attached by name fails the sixth.

mod serving_support;

use std::path::{Path, PathBuf};

use serde_json::Value;
use serving_support::*;

fn json(path: impl AsRef<Path>, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    let run = ir(path, &all);
    assert!(run.ok(), "{}", run.stderr);
    run.json()
}

fn node<'a>(ir: &'a Value, id: &str) -> &'a Value {
    ir["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap_or_else(|| panic!("no node {id}"))
}

fn observed(dir: &Path, name: &str, units: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, format!("observed-version: 1\ndeployment: moe-pd\ntaken-at: 100\nunits:\n{units}")).unwrap();
    p.to_string_lossy().into_owned()
}

const LEADER: &str = "  - {unit: \"moe-pd#pool/readers/unit\", pool: readers, revision: 14fb9d92f99a, role: leader, drained: no, ready: 2, restarts: RESTARTS}\n";

#[test]
fn every_input_is_in_the_key_and_each_ir_is_cached_under_its_own() {
    let d = example().join("deployments/moe-pd");
    let plain = json(&d, &[]);
    let rendered = json(&d, &["--target", "dynamo"]);
    assert_eq!(plain["key"]["spec"], rendered["key"]["spec"], "one deployment");
    assert_ne!(plain["key"]["lock"], rendered["key"]["lock"], "with no lock, rendered on one target it is that target's revision");
    assert_ne!(plain["key"], rendered["key"], "rendered on a target, another IR: another key");
    let dir = fresh("obs");
    let (a, b) = (observed(&dir, "a.yaml", &LEADER.replace("RESTARTS", "0")), observed(&dir, "b.yaml", &LEADER.replace("RESTARTS", "5")));
    let (oa, ob) = (json(&d, &["--observed", &a]), json(&d, &["--observed", &b]));
    assert_ne!(oa["key"], ob["key"], "two observed states, two keys");
    // Each IR cached under its own name; none refused as not its key.
    let into = fresh("ir-into").join("ir");
    let into_s = into.to_string_lossy().into_owned();
    for args in [vec![], vec!["--target", "dynamo"], vec!["--observed", a.as_str()], vec!["--observed", b.as_str()]] {
        let mut all = vec!["--into", into_s.as_str()];
        all.extend(args);
        let run = ir(&d, &all);
        assert!(run.ok(), "{}", run.stderr);
    }
    assert_eq!(std::fs::read_dir(&into).unwrap().count(), 4, "four IRs, four artefacts");
}

#[test]
fn the_same_profile_from_two_folders_builds_the_same_ir() {
    let root = fresh("profile-twice");
    copy_tree(&example(), &root);
    copy_tree(&tree("serving-step-loop"), &root);
    let text = std::fs::read_to_string(root.join(".profiles/afd-one.yaml")).unwrap();
    let (p1, p2) = (fresh("p1").join("afd-one.yaml"), fresh("p2").join("afd-one.yaml"));
    std::fs::write(&p1, &text).unwrap();
    std::fs::write(&p2, &text).unwrap();
    let d = root.join("deployments/afd-one");
    let a = json(&d, &["--profile", &p1.to_string_lossy()]);
    let b = json(&d, &["--profile", &p2.to_string_lossy()]);
    assert_eq!(a["digest"], b["digest"]);
    assert_eq!(a["key"], b["key"]);
    assert!(!serde_json::to_string(&a).unwrap().contains(&*p1.to_string_lossy()), "no local path in the IR");
}

#[test]
fn a_signature_is_the_nodes_own_declared_content() {
    let base = json(example().join("deployments/moe-pd"), &[]);
    let copy = edited_example(&[(
        "deployments/moe-pd/deployment.yaml",
        "description: moe-model-a read and written on separate pools",
        "description: moe-model-a, read and written on separate pools",
    )]);
    let described = json(Path::new(&copy).join("deployments/moe-pd"), &[]);
    assert_ne!(base["key"]["spec"], described["key"]["spec"], "another description is another revision");
    assert_eq!(node(&base, "moe-pd#route")["sig"], node(&described, "moe-pd#route")["sig"], "and the route's signature stays");
    let dir = fresh("obs-sig");
    let d = example().join("deployments/moe-pd");
    let a = json(&d, &["--observed", &observed(&dir, "a.yaml", &LEADER.replace("RESTARTS", "0"))]);
    let b = json(&d, &["--observed", &observed(&dir, "b.yaml", &LEADER.replace("RESTARTS", "5"))]);
    assert_eq!(node(&a, "moe-pd#pool/readers/unit")["sig"], node(&b, "moe-pd#pool/readers/unit")["sig"], "what a target said moves no signature");
    assert_eq!(node(&a, "moe-pd#pool/readers/unit")["sig"], node(&base, "moe-pd#pool/readers/unit")["sig"]);
}

#[test]
fn each_observed_unit_is_an_o_node_beside_what_it_observes() {
    let dir = fresh("obs-o");
    let units = format!(
        "{}{}{}",
        LEADER.replace("RESTARTS", "7").replace("drained: no", "drained: yes"),
        "  - {unit: \"moe-pd#pool/readers/unit\", pool: readers, revision: aaaaaaaaaaaa, role: leader, ready: 2}\n",
        "  - {unit: \"moe-pd#pool/readers/unit\", pool: readers, revision: 14fb9d92f99a, role: worker, restarts: 0}\n",
    );
    let ir = json(example().join("deployments/moe-pd"), &["--observed", &observed(&dir, "o.yaml", &units)]);
    let o: Vec<&Value> = ir["nodes"].as_array().unwrap().iter().filter(|n| n["level"] == "O").collect();
    assert_eq!(o.len(), 3, "one per (unit, role, revision): {o:#?}");
    assert!(o.iter().all(|n| n["attrs"]["observes"] == "moe-pd#pool/readers/unit"));
    let restarted = o.iter().find(|n| n["attrs"]["role"] == "leader" && n["attrs"]["revision"] == "14fb9d92f99a").unwrap();
    assert_eq!((&restarted["attrs"]["restarts"], &restarted["attrs"]["drained"]), (&Value::from(7), &Value::from(true)), "nothing overwritten");
    assert!(node(&ir, "moe-pd#pool/readers/unit")["attrs"].as_object().unwrap().keys().all(|k| !k.starts_with("observed.")));
}

#[test]
fn a_plugin_ops_ir_is_read_by_propose() {
    let root = fresh("plugin-read");
    copy_tree(&example(), &root);
    copy_tree(&tree("serving-ir"), &root);
    let d = root.join("deployments/ir-plugin");
    let built = json(&d, &[]);
    assert_eq!(built["versions"]["namespaces"]["plugin:ir-ahead"], 3, "versioned by the ops it adds (`ops-version: 3`), never its build (2.1)");
    let run = propose(&d, &["--json"]);
    assert!(run.ok(), "{}", run.stderr);
    let refusals = run.json()["refusals"].clone();
    assert!(refusals.as_array().unwrap().iter().all(|r| r["rule"] != "ir/an-ir-this-consumer-does-not-read"), "{refusals:#}");
}

#[test]
fn a_measurement_is_attached_to_the_revision_it_was_taken_on_only() {
    let latency = |ir: &Value| node(ir, "chat-a#route")["demand"]["latency"]["first-reply-within"].clone();
    let base = json(example().join("deployments/chat-a"), &[]);
    assert_eq!(latency(&base)["provenance"]["kind"], "measured");
    let copy = edited_example(&[("deployments/chat-a/deployment.yaml", "unit: {devices-per-pod: 1, parallel: {tp: 1}}", "unit: {devices-per-pod: 2, parallel: {tp: 2}}")]);
    let changed: PathBuf = Path::new(&copy).join("deployments/chat-a");
    let check = run_in(None, &["check", &copy]);
    assert!(check.ok(), "{}", check.stderr);
    let after = json(&changed, &[]);
    assert_ne!(after["key"]["spec"], base["key"]["spec"]);
    assert_eq!(latency(&after)["provenance"]["kind"], "unknown", "nobody measured this revision: {}", latency(&after));
    assert!(latency(&after)["provenance"]["why"].as_str().unwrap().contains("nobody measured it"));
}

#[test]
fn a_hand_off_inside_a_pool_is_pinned_to_its_unit() {
    let ir = json(example().join("deployments/moe-pd"), &[]);
    let h = ir["hyperedges"].as_array().unwrap().iter().find(|h| h["id"] == "moe-pd#hand-off/dispatch").unwrap();
    assert_eq!(h["pins"]["within"], serde_json::json!(["moe-pd#pool/writers/unit"]));
    assert_eq!(h["attrs"]["within"], "moe-pd#pool/writers", "named by id");
}
