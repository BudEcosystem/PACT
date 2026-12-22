//! The journey of a live change, through the binary: render the revision that
//! runs, read its objects back (`pact observe --json`), add what no object
//! says (`taken-at`, `running`, `capacity`), edit the catalogue, lock, and
//! plan (`pact plan-change`). What the plan replaces is what the edit moved:
//! a unit of several machines is one unit, a line only the lock sees moves
//! the units that read it, and a state no target could be in plans nothing.

mod serving_support;
use serving_support::*;

use serde_json::{Value, json};

/// One deployment running at the revision the worked catalogue gives it.
struct Site {
    root: String,
    deployment: &'static str,
    target: &'static str,
    /// `pact observe --json`, with `taken-at`, `running` and `capacity`.
    state: Value,
}

/// An edit of an observed state.
type Edit<'a> = &'a dyn Fn(&mut Value);

fn ran(args: &[&str]) -> Run {
    let r = run_in(None, args);
    assert_eq!(r.code, 0, "{args:?}\n{}\n{}", r.stdout, r.stderr);
    r
}

impl Site {
    fn new(deployment: &'static str, target: &'static str, free: &[(&str, u64, u64)]) -> Site {
        Site::of(&[], deployment, target, free)
    }

    /// The same of the worked catalogue with `edits`.
    fn of(edits: &[(&str, &str, &str)], deployment: &'static str, target: &'static str, free: &[(&str, u64, u64)]) -> Site {
        let root = edited_example(edits);
        let dep = format!("{root}/deployments/{deployment}");
        ran(&["check", "--lock", &dep]);
        let compiled = ran(&["compile", &dep]).json();
        let to = fresh("rendered").join("out");
        ran(&["render", &dep, "--target", target, "--to", &to.to_string_lossy()]);
        let mut state = ran(&["observe", &dep, "--target", target, "--objects", &to.to_string_lossy(), "--json"]).json();
        let lock = compiled["revision"]["lock"].as_str().unwrap();
        state["taken-at"] = json!(100);
        state["control-plane"] = json!({"schema": "pact.dev/v1", "walker-ir": "2", "reconciler": "1"});
        state["time-sync"] = json!(true);
        state["running"] = json!([{
            "spec": compiled["revision"]["spec"], "lock": lock,
            "short": lock.trim_start_matches("sha256:")[..12], "compiled": compiled,
        }]);
        state["capacity"] = free.iter().map(|(c, free, total)| (c.to_string(), json!({"free": free, "total": total}))).collect();
        for u in state["units"].as_array_mut().unwrap() {
            u["generation"] = json!(1);
            u["ready"] = u["replicas"].clone();
        }
        Site { root, deployment, target, state }
    }

    /// The catalogue with `edits`, locked again; the plan of the change.
    fn change(&self, edits: &[(&str, &str, &str)]) -> (Run, Value) {
        for (file, from, to) in edits {
            let p = format!("{}/{file}", self.root);
            let text = std::fs::read_to_string(&p).unwrap();
            assert!(text.contains(from), "{file} holds {from:?}");
            std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
        }
        ran(&["check", "--lock", &format!("{}/deployments/{}", self.root, self.deployment)]);
        self.plan(&self.state)
    }

    fn plan(&self, state: &Value) -> (Run, Value) {
        let file = fresh("observed").join("observed.json");
        std::fs::write(&file, state.to_string()).unwrap();
        let dep = format!("{}/deployments/{}", self.root, self.deployment);
        let r = run_in(None, &["plan-change", &dep, "--observed", &file.to_string_lossy(), "--target", self.target, "--json"]);
        let doc = serde_json::from_str(&r.stdout).unwrap_or(Value::Null);
        (r, doc)
    }
}

fn ops(doc: &Value) -> Vec<String> {
    doc["plan"]["ops"].as_array().into_iter().flatten().filter_map(|o| o["op"].as_str().map(str::to_string)).collect()
}

/// `pool → action` of the diff's units.
fn actions(doc: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = doc["diff"]["units"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| (u["pool"].as_str().unwrap().to_string(), u["action"].as_str().unwrap().to_string()))
        .collect();
    out.sort();
    out
}

fn all(doc: &Value, action: &str) -> bool {
    let a = actions(doc);
    !a.is_empty() && a.iter().all(|(_, x)| x == action)
}

/// A unit of two machines is observed as a leader's row and a worker's, and
/// is one unit: with one running and no device free, nothing can be taken
/// down and nothing brought up beside it.
///
/// Mutation, measured: `members::folded` handing its rows back as they came
/// plans an interleaved change that stops the only unit.
#[test]
fn a_unit_of_two_machines_is_one_unit() {
    let s = Site::new("chat-pp2", "lws", &[("gpu-48g", 0, 8)]);
    assert_eq!(s.state["units"].as_array().unwrap().len(), 2, "{:#}", s.state["units"]);
    let (r, doc) = s.change(&[("deployments/chat-pp2/deployment.yaml", "device-fraction: 0.9", "device-fraction: 0.88")]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(r.stderr.contains("serving/no-plan-keeps-every-invariant"), "{}", r.stderr);
    assert!(ops(&doc).is_empty(), "{doc:#}");
    assert_eq!(doc["diff"]["units"].as_array().unwrap().len(), 1, "{:#}", doc["diff"]["units"]);
}

/// Mutations, measured: `lock_inputs` reading only the entry's `inputs:`
/// keeps every unit; `pools_of_input` answering no pool does too.
#[test]
fn a_model_or_a_site_that_moved_replaces_what_reads_it() {
    let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let (r, doc) = s.change(&[("catalog.yaml", "value: 16 GB", "value: 17 GB")]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(all(&doc, "replace"), "{:#}", doc["diff"]);
    assert_eq!(doc["diff"]["classes"], json!(["U"]));
    let why = doc["plan"]["gate"]["reasons"].to_string();
    assert!(why.contains("models-change"), "{why}");
    assert!(!ops(&doc).is_empty(), "{doc:#}");

    // The device class it runs on.
    let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let (_, doc) = s.change(&[("clusters/site-a/cluster.yaml", "memory: 80 GB", "memory: 81 GB")]);
    assert!(all(&doc, "replace"), "{:#}", doc["diff"]);

    // A sentence about the site is about nothing that runs.
    let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let (r, doc) = s.change(&[("clusters/site-a/cluster.yaml", "description: Site A, racks", "description: The first site, racks")]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(all(&doc, "keep"), "{:#}", doc["diff"]);
}

/// What nobody says is said not to be known. Mutation, measured: leaving the
/// flag out fails this.
#[test]
fn a_lock_whose_inputs_nobody_says_is_flagged() {
    let mut s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let short = s.state["running"][0]["short"].as_str().unwrap().to_string();
    let flag = format!("lock-inputs-not-known:{short}");
    let edit = [("catalog.yaml", "value: 16 GB", "value: 17 GB")];
    let (_, doc) = s.change(&edit);
    assert!(!doc["plan"]["flags"].to_string().contains(&flag), "{:#}", doc["plan"]["flags"]);
    s.state["running"][0]["compiled"]["revision"].as_object_mut().unwrap().remove("inputs");
    let (_, doc) = s.plan(&s.state);
    assert!(doc["plan"]["flags"].to_string().contains(&flag), "{:#}", doc["plan"]["flags"]);
}

/// A deployment moved to another site, and a store no pool is home to,
/// touch every pool. Mutations, measured: with the last resort of
/// `pools_touched` taken out, a `keeps:` path that names no pool keeps every
/// unit; so does `cluster:` once neither its path nor its record says all.
#[test]
fn a_change_that_names_no_pool_touches_every_pool() {
    let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let (from, to) = (format!("{}/clusters/site-a", s.root), format!("{}/clusters/site-c", s.root));
    copy_tree(std::path::Path::new(&from), std::path::Path::new(&to));
    let (_, doc) = s.change(&[("deployments/chat-a/deployment.yaml", "cluster: site-a", "cluster: site-c")]);
    assert!(all(&doc, "replace"), "{:#}", doc["diff"]);

    let d = "deployments/chat-a/deployment.yaml";
    let kept = "keeps:\n  prompts: {kind: kv, tiers: {device: {medium: device, scope: unit}, host: {medium: host, scope: node, holds: 64 GiB}}, forgets: {by: lease, after: 60s}, found-by: prefix, kept-apart-by: tenant}\nroute:\n";
    let s = Site::of(&[(d, "route:\n", kept)], "chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let (_, doc) = s.change(&[(d, "medium: host, scope: node", "medium: host, scope: unit")]);
    assert_eq!(doc["diff"]["classes"], json!(["U"]), "{:#}", doc["diff"]);
    assert!(all(&doc, "replace"), "{:#}", doc["diff"]);
}

/// Another spelling of what runs changes nothing.
///
/// Mutation, measured: `fields::normal` handing its value back as written
/// replaces every unit.
#[test]
fn a_change_of_spelling_replaces_nothing() {
    let d = "deployments/chat-a/deployment.yaml";
    let device = "    runs-on: {devices: [{class: gpu-80g}]}\n";
    let own = format!("{device}    precision: {{weights: bf16}}\n");
    for edit in [(d, "batch.max-running: \"128\"", "batch.max-running: 128"), (d, device, own.as_str())] {
        let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
        let (r, doc) = s.change(&[edit]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(all(&doc, "keep"), "{edit:?}\n{:#}", doc["diff"]);
        assert_eq!(doc["diff"]["changes"], json!([]), "{edit:?}");
    }
    let s = Site::new("chat-pp2", "lws", &[("gpu-48g", 8, 16)]);
    let (_, doc) = s.change(&[("deployments/chat-pp2/deployment.yaml", "    runs: [read-prompt, write-answer]", "    runs: [write-answer, read-prompt]")]);
    assert!(all(&doc, "keep"), "{:#}", doc["diff"]);
}

/// A stored compile output is the revision it is filed under, as it was
/// printed. Mutations, measured: dropping the digest check plans from the
/// edited file; dropping the `spec` check plans from the wrong entry.
#[test]
fn a_stored_revision_is_what_it_is_filed_as() {
    let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let dir = fresh("stored");
    let filed = |compiled: &Value| {
        let file = dir.join("r.json");
        std::fs::write(&file, serde_json::to_string_pretty(compiled).unwrap()).unwrap();
        let mut state = s.state.clone();
        let entry = state["running"][0].as_object_mut().unwrap();
        entry.remove("compiled");
        entry.insert("file".into(), json!(file.to_string_lossy()));
        s.plan(&state).0
    };
    let compiled = s.state["running"][0]["compiled"].clone();
    let whole = filed(&compiled);
    assert_eq!(whole.code, 0, "{}", whole.stderr);
    let mut edited = compiled.clone();
    edited["pools"][0]["engine"]["version"] = json!("0.0.1");
    let r = filed(&edited);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(r.stderr.contains("it was edited"), "{}", r.stderr);

    for (key, value) in [("spec", json!(format!("sha256:{}", "0".repeat(64)))), ("short", json!("000000000000"))] {
        let mut state = s.state.clone();
        state["running"][0][key] = value;
        let (r, _) = s.plan(&state);
        assert_eq!(r.code, 1, "{key}: {}", r.stdout);
    }
}

/// A state no target could be in plans nothing, says why, and does not hang
/// or fall over. Mutations, measured: `impossible` answering `None` accepts
/// the share, the free devices and the fence, and runs on for the count.
#[test]
fn a_state_no_target_could_be_in_plans_nothing() {
    let s = Site::new("chat-a", "kserve", &[("gpu-80g", 8, 16)]);
    let short = s.state["running"][0]["short"].as_str().unwrap().to_string();
    let with = |f: &dyn Fn(&mut Value)| {
        let mut state = s.state.clone();
        f(&mut state);
        s.plan(&state).0
    };
    let whole = with(&|v| v["splits"] = json!({short.clone(): 1.0}));
    assert_eq!(whole.code, 0, "{}", whole.stderr);
    // (what, the word the refusal says it with, the edit)
    let bad: [(&str, &str, Edit); 6] = [
        ("a share over one", "share", &|v| v["splits"] = json!({short.clone(): 7.0})),
        ("a key it does not have", "split-now", &|v| v["split-now"] = json!({short.clone(): 1.0})),
        ("more units than any site runs", "more than 10000 units", &|v| {
            v["units"][0]["replicas"] = json!(900_000_000_000_i64);
            v["units"][0]["ready"] = json!(900_000_000_000_i64);
        }),
        ("more free than there are", "free", &|v| v["capacity"]["gpu-80g"] = json!({"free": 17, "total": 16})),
        ("a number no count reaches", "gpu-80g", &|v| v["capacity"]["gpu-80g"] = json!({"free": u64::MAX, "total": u64::MAX})),
        ("a generation with none above it", "generation", &|v| {
            v["fence"] = json!({"holder": "pact", "generation": u64::MAX, "lease-until": 0});
        }),
    ];
    for (what, word, f) in bad {
        let began = std::time::Instant::now();
        let r = with(f);
        assert_eq!(r.code, 1, "{what}: {}\n{}", r.stdout, r.stderr);
        assert!(!r.stderr.contains("panicked") && r.stderr.contains(word), "{what}: {}", r.stderr);
        assert!(began.elapsed().as_secs() < 20, "{what} took {:?}", began.elapsed());
    }
}
