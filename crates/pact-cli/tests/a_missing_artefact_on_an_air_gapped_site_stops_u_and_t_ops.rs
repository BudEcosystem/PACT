//! **A missing artefact on an air-gapped site stops U and T ops** (docs/102
//! §6.7 "Air-gapped", §8.2; §10 "air-gapped site, artefact missing"; §17.12
//! "recorded as not built": `pact bundle` refused it, `pact plan-change` did
//! not read the bundle).
//!
//! The air-gapped edge fixture (`tests/trees/serving-airgap`, laid over the
//! worked catalogue in a copy; the tree itself is not changed) runs `r1`:
//! `edge-chat` on its one-processor box, served from the bundle `r1` was
//! given. Then:
//!
//! - **`r2` loads new weights** (`weights.artefact: edge-weights-2`, a start
//!   setting: class U). Planned with `--bundle` of `r1`'s bundle, its build
//!   is refused `serving/an-artefact-the-site-does-not-hold`, naming the op,
//!   the pool and the weights by name and digest; with no `--bundle` the
//!   site is taken to hold nothing, and it is refused the same way; with
//!   `r2`'s own bundle it plans.
//! - **`r3` changes only its admission** (`route.admits`, class A): it
//!   starts no unit, and it plans even from a bundle missing its weights.
//! - A file of the bundle that does not verify is not held.
//!
//! Mutation, measured (each by hand, then restored):
//! - `plan_change.rs` not reading `--bundle` (no `site` in the options):
//!   fails `a_build_needing_weights_the_site_lacks_is_refused` and
//!   `a_file_that_does_not_verify_is_not_held`;
//! - `airgap::refusals` checking every op (not only builds and rebuilds):
//!   fails all three (`an_admission_change_starts_no_unit_and_still_plans`
//!   among them: its shift is refused);
//! - `airgap::held` keeping a file that does not verify: fails
//!   `a_file_that_does_not_verify_is_not_held`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const NOT_HELD: &str = "serving/an-artefact-the-site-does-not-hold";

const SERVED_HERE: (&str, &str, &str) = (
    "catalog.yaml",
    "        deployment: chat-a\n",
    "        deployment: chat-a\n      - runtime: offline-engine\n        deployment: edge-chat\n",
);

/// The second cut of the weights, as the site would import them.
const WEIGHTS_2: &[u8] = b"edge weights, second cut (illustrative)\n";

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn ok(args: &[&str]) -> Run {
    let r = run_in(None, args);
    assert_eq!(r.code, 0, "{args:?}\n{}\n{}", r.stdout, r.stderr);
    r
}

fn sha256(bytes: &[u8]) -> String {
    pact_control::bundle::check::sha256(bytes)
}

struct Site {
    root: PathBuf,
    deployment: PathBuf,
    observed: String,
    source: PathBuf,
    r1_text: String,
    bundle_r1: PathBuf,
}

/// The edge copy running r1 (bundled), the second weights recorded and in
/// the source folder.
fn site() -> Site {
    let root = fresh("airgap-change");
    copy_tree(&example(), &root);
    copy_tree(&tree("serving-airgap"), &root);
    let (file, from, to) = SERVED_HERE;
    let cat = root.join(file);
    let text = std::fs::read_to_string(&cat).unwrap();
    assert!(text.contains(from));
    std::fs::write(&cat, text.replacen(from, to, 1)).unwrap();
    let digest = sha256(WEIGHTS_2);
    std::fs::write(
        root.join("records/artefacts/edge-weights-2.yaml"),
        format!("# The second cut of chat-model-a's weights. Illustrative.\ndescription: The weights of chat-model-a, second cut, one file.\nartefact: weights\ndigest: \"{digest}\"\nfetches-at-start: no\n"),
    )
    .unwrap();
    let source = fresh("airgap-change-source");
    copy_tree(&tree("serving-airgap").join(".artefacts"), &source);
    std::fs::write(source.join(format!("sha256-{}", digest.trim_start_matches("sha256:"))), WEIGHTS_2).unwrap();

    let deployment = root.join("deployments/edge-chat");
    let r1_text = std::fs::read_to_string(deployment.join("deployment.yaml")).unwrap();
    ok(&["check", "--lock", &s(&deployment)]);
    let compiled = ok(&["compile", &s(&deployment)]).json();
    let lock = compiled["revision"]["lock"].as_str().expect("locked").to_string();
    let short = lock.trim_start_matches("sha256:")[..12].to_string();
    let bundle_r1 = fresh("airgap-change-r1");
    ok(&["bundle", &s(&deployment), "--from", &s(&source), "--to", &s(&bundle_r1)]);

    let dir = fresh("airgap-change-observed");
    std::fs::write(dir.join("r1.json"), serde_json::to_string_pretty(&compiled).unwrap()).unwrap();
    let units: Vec<serde_json::Value> = compiled["pools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| serde_json::json!({"unit": p["unit"]["id"], "pool": p["name"], "revision": short, "generation": 1, "replicas": 1, "ready": 1, "restarts": 0}))
        .collect();
    let doc = serde_json::json!({
        "observed-version": 1,
        "deployment": "edge-chat",
        "taken-at": 100,
        "generation-seen": 1,
        "control-plane": {"schema": "pact.dev/v1", "walker-ir": "2", "reconciler": "1"},
        "time-sync": true,
        "units": units,
        "running": [{"spec": compiled["revision"]["spec"], "lock": lock, "short": short, "file": "r1.json"}],
        "capacity": {"cpu-box": {"free": 1, "total": 2}},
    });
    let observed = dir.join("observed.json");
    std::fs::write(&observed, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    Site {
        root,
        deployment,
        observed: s(&observed),
        source,
        r1_text,
        bundle_r1,
    }
}

impl Site {
    /// The deployment written as `text` and locked.
    fn write(&self, text: &str) {
        std::fs::write(self.deployment.join("deployment.yaml"), text).unwrap();
        ok(&["check", "--lock", &s(&self.deployment)]);
    }

    fn plan(&self, bundles: &[&Path]) -> Run {
        let mut args = vec!["plan-change".to_string(), s(&self.deployment), "--observed".into(), self.observed.clone(), "--target".into(), "bare-metal".into()];
        for b in bundles {
            args.push("--bundle".into());
            args.push(s(b));
        }
        args.push("--json".into());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run_in(None, &args)
    }

    fn r2(&self) -> String {
        let from = "weights.artefact: edge-weights\n";
        assert!(self.r1_text.contains(from));
        self.r1_text.replacen(from, "weights.artefact: edge-weights-2\n", 1)
    }
}

fn ops(r: &Run) -> Vec<String> {
    r.json()["plan"]["ops"].as_array().unwrap().iter().map(|o| o["op"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_build_needing_weights_the_site_lacks_is_refused() {
    let site = site();
    site.write(&site.r2());
    let digest = sha256(WEIGHTS_2);

    let r = site.plan(&[&site.bundle_r1]);
    assert_eq!((r.code, r.count(NOT_HELD)), (1, 1), "{}\n{}", r.stdout, r.stderr);
    for part in ["build-pool", "'together'", "the weights 'edge-weights-2'", digest.as_str(), "no way out"] {
        assert!(r.stderr.contains(part), "{part} in {}", r.stderr);
    }
    assert_eq!(r.json()["plan"]["status"]["status"], "refused");
    assert!(!r.stderr.contains("'edge-tokenizer'"), "what the site holds is not named: {}", r.stderr);

    // No bundle given: what the site holds is not known, and never passes.
    let r = site.plan(&[]);
    assert_eq!((r.code, r.count(NOT_HELD)), (1, 1), "{}", r.stderr);

    // r2's own bundle: it plans.
    let bundle_r2 = fresh("airgap-change-r2");
    ok(&["bundle", &s(&site.deployment), "--from", &s(&site.source), "--to", &s(&bundle_r2)]);
    let r = site.plan(&[&site.bundle_r1, &bundle_r2]);
    assert_eq!((r.code, r.count(NOT_HELD)), (0, 0), "{}\n{}", r.stdout, r.stderr);
    assert!(ops(&r).iter().any(|o| o == "build-pool"), "{:?}", ops(&r));
}

#[test]
fn an_admission_change_starts_no_unit_and_still_plans() {
    let site = site();
    let from = "  admits: {memory-under: 0.9}\n";
    assert!(site.r1_text.contains(from));
    site.write(&site.r1_text.replacen(from, "  admits: {memory-under: 0.8}\n", 1));
    // A bundle that lacks the weights.
    let lacking = fresh("airgap-change-lacking");
    copy_tree(&site.bundle_r1, &lacking);
    let weights = lacking.join("artefacts").join(format!("sha256-{}", "70375ca6b337855a3da05744834fbfb50c5313570849282848153aca96b38de9"));
    std::fs::remove_file(&weights).unwrap();
    let r = site.plan(&[&lacking]);
    assert_eq!((r.code, r.count(NOT_HELD)), (0, 0), "{}\n{}", r.stdout, r.stderr);
    let classes = r.json()["plan"]["classes"].clone();
    assert_eq!(classes, serde_json::json!(["A"]), "{classes}");
    assert!(ops(&r).iter().all(|o| o != "build-pool" && o != "rebuild"), "{:?}", ops(&r));
}

#[test]
fn a_file_that_does_not_verify_is_not_held() {
    let site = site();
    site.write(&site.r2());
    let bundle_r2 = fresh("airgap-change-r2");
    ok(&["bundle", &s(&site.deployment), "--from", &s(&site.source), "--to", &s(&bundle_r2)]);
    let file = bundle_r2.join("artefacts").join(format!("sha256-{}", sha256(WEIGHTS_2).trim_start_matches("sha256:")));
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[0] ^= 1;
    std::fs::write(&file, bytes).unwrap();
    let r = site.plan(&[&bundle_r2]);
    assert_eq!((r.code, r.count(NOT_HELD)), (1, 1), "{}", r.stderr);
    assert!(r.stderr.contains("'edge-weights-2'"), "{}", r.stderr);
    let _ = &site.root;
}

/// Mutation, measured: reading whatever path the manifest names fails this.
#[test]
fn a_manifest_that_points_outside_its_bundle_holds_nothing_there() {
    let site = site();
    site.write(&site.r2());
    let bundle_r2 = fresh("airgap-change-r2");
    ok(&["bundle", &s(&site.deployment), "--from", &s(&site.source), "--to", &s(&bundle_r2)]);
    let name = format!("sha256-{}", sha256(WEIGHTS_2).trim_start_matches("sha256:"));
    let manifest = bundle_r2.join("manifest.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let from = format!("artefacts/{name}");
    assert!(text.contains(&from));
    std::fs::write(&manifest, text.replace(&from, &s(&site.source.join(&name)))).unwrap();
    let r = site.plan(&[&bundle_r2]);
    assert_eq!((r.code, r.count(NOT_HELD)), (1, 1), "{}", r.stderr);
}
