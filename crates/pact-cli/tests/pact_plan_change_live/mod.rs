//! The live-change fixture for `pact plan-change`'s own tests, through the
//! binary: a copy of the worked catalogue with `tests/trees/serving-live`
//! laid over it; r12 (from the tree's README) written, locked and compiled,
//! its compile output kept beside an observed state in a folder of its own
//! (outside the catalogue, named by the state as `file:`); then r13 written
//! back and locked.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use crate::serving_support::*;

/// One scene: the catalogue, the deployment's folder, and the observed
/// state's folder.
pub struct Scene {
    pub root: PathBuf,
    pub deployment: PathBuf,
    pub observed_dir: PathBuf,
    pub r12_short: String,
    pub r12_lock: String,
    pub r12_text: String,
    pub r13_text: String,
}

fn r12_text() -> String {
    let readme = std::fs::read_to_string(repo().join("tests/trees/serving-live/README.md")).unwrap();
    let start = readme.find("```yaml\n").unwrap() + "```yaml\n".len();
    let end = start + readme[start..].find("```").unwrap();
    readme[start..end].to_string()
}

fn ok(args: &[&str]) -> Run {
    let r = run_in(None, args);
    assert_eq!(r.code, 0, "{args:?}\n{}\n{}", r.stdout, r.stderr);
    r
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The scene, r13 locked as the target.
pub fn scene() -> Scene {
    let root = fresh("plan-change");
    copy_tree(&repo().join("examples/serving"), &root);
    copy_tree(&tree("serving-live"), &root);
    let deployment = root.join("deployments/chat-live");
    let file = deployment.join("deployment.yaml");
    let r13_text = std::fs::read_to_string(&file).unwrap();
    let r12_text = r12_text();
    std::fs::write(&file, &r12_text).unwrap();
    ok(&["check", "--lock", &s(&deployment)]);
    let compiled = ok(&["compile", &s(&deployment)]).json();
    let r12_lock = compiled["revision"]["lock"].as_str().expect("locked").to_string();
    let r12_short = r12_lock.trim_start_matches("sha256:")[..12].to_string();
    let observed_dir = fresh("plan-change-observed");
    std::fs::write(observed_dir.join("r12.json"), serde_json::to_string_pretty(&compiled).unwrap()).unwrap();
    std::fs::write(&file, &r13_text).unwrap();
    ok(&["check", "--lock", &s(&deployment)]);
    Scene {
        root,
        deployment,
        observed_dir,
        r12_short,
        r12_lock,
        r12_text,
        r13_text,
    }
}

impl Scene {
    /// An observed state in which r12 runs `units` of its pool, with `free`
    /// of sixteen devices free, written as `name` in the observed folder.
    pub fn observed(&self, name: &str, units: i64, free: u64) -> String {
        let compiled: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(self.observed_dir.join("r12.json")).unwrap()).unwrap();
        let pools = compiled["pools"].as_array().unwrap();
        let units: Vec<serde_json::Value> = pools
            .iter()
            .map(|p| {
                serde_json::json!({
                    "unit": p["unit"]["id"], "pool": p["name"], "revision": self.r12_short,
                    "generation": 1, "replicas": units, "ready": units, "restarts": 0
                })
            })
            .collect();
        let doc = serde_json::json!({
            "observed-version": 1,
            "deployment": "chat-live",
            "taken-at": 100,
            "generation-seen": 1,
            "control-plane": {"schema": "pact.dev/v1", "walker-ir": "2", "reconciler": "1"},
            "time-sync": true,
            "units": units,
            "running": [{"spec": compiled["revision"]["spec"], "lock": self.r12_lock, "short": self.r12_short, "file": "r12.json"}],
            "capacity": {"gpu-80g": {"free": free, "total": 16}},
        });
        let path = self.observed_dir.join(name);
        std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
        s(&path)
    }

    pub fn dep(&self) -> String {
        s(&self.deployment)
    }
}
