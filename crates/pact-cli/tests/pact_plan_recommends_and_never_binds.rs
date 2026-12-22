//! `pact plan` recommends a deployment for a demand and binds nothing
//! (docs/101 §11 phase 5, §10 price 2: "no planner verdict is a binding";
//! plan §4.5). On `tests/trees/serving-plan`.
//!
//! What "never binds" is held to: the recommendation says `binds: false`;
//! the draft writes no `served-by`, no binding and no `expects:` (the volume
//! is the host's); the catalogue it read is byte-for-byte what it was; and
//! `--to DIR` writes `DIR/deployment.yaml` and nothing else — no row, no
//! `bindings/`, no `measurements/` — never over a file that is there. The
//! draft, laid into a copy of the catalogue, checks clean.
//!
//! Mutations, measured: `Recommendation::binds` set `true` fails
//! `the_recommendation_binds_nothing`; `--to` also writing
//! `measurements/<d>.yaml` from the predictions fails
//! `to_writes_the_draft_and_nothing_else`; dropping the `exists()` guard
//! fails `to_never_writes_over_a_deployment`; `serving::plan::run`
//! answering with the foundation's not-built-yet stub fails
//! `the_usage_names_pact_plan_and_it_runs` (and every other test here).

mod serving_support;

use std::collections::BTreeMap;
use std::path::Path;

use serving_support::*;

const DEMAND: &str = "tests/trees/serving-plan/demand.json";

fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                out.insert(p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn copy() -> std::path::PathBuf {
    let dst = fresh("plan");
    copy_tree(&tree("serving-plan"), &dst);
    dst
}

#[test]
fn the_usage_names_pact_plan_and_it_runs() {
    let usage = pact().arg("help").output().expect("runs");
    assert!(String::from_utf8_lossy(&usage.stdout).contains("    pact plan <"), "the usage names `pact plan`");
    let r = plan(tree("serving-plan"), &["--demand", DEMAND]);
    assert_eq!(r.code, 0, "{}\n{}", r.stdout, r.stderr);
    assert_eq!(r.count("cli/not-built-yet"), 0);
    assert!(r.stdout.contains("Recommended: "), "{}", r.stdout);
}

#[test]
fn the_recommendation_binds_nothing() {
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--json"]).json();
    assert_eq!(v["binds"], false, "a plan never binds");
    assert!(v["chosen"].is_u64(), "{v}");
    let draft = v["draft"].as_str().expect("a draft");
    let doc = pact_doc::parse_yaml(draft, camino::Utf8Path::new("deployment.yaml")).unwrap().to_json();
    for never in ["served-by", "bindings", "binding", "measurements", "expects"] {
        assert!(doc.get(never).is_none(), "the draft writes `{never}:`\n{draft}");
    }
    assert!(!draft.contains("served-by:"), "{draft}");
    assert_eq!(doc["uses"].as_array().map(Vec::len), Some(1), "{draft}");
    assert_eq!(doc["decided"]["uses"]["how"], "pinned", "{draft}");
    let replicas = doc["replicas"]["pools"].as_object().expect("replica bounds");
    for (pool, bounds) in replicas {
        assert_eq!(bounds, &serde_json::json!({"at-least": 1}), "pool '{pool}': only the floor; the count is the host's");
    }
}

#[test]
fn the_catalogue_it_read_is_unchanged() {
    let dst = copy();
    let before = files(&dst);
    let r = plan(&dst, &["--demand", &dst.join("demand.json").to_string_lossy()]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(files(&dst), before, "`pact plan` without `--to` writes nothing");
}

#[test]
fn to_writes_the_draft_and_nothing_else() {
    let dst = copy();
    let before = files(&dst);
    let to = dst.join("deployments/chat-model-x");
    let r = plan(&dst, &["--demand", &dst.join("demand.json").to_string_lossy(), "--to", &to.to_string_lossy(), "--json"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let v = r.json();
    let after = files(&dst);
    let added: Vec<&String> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    assert_eq!(added, vec!["deployments/chat-model-x/deployment.yaml"], "only the draft is written");
    for (k, bytes) in &before {
        assert_eq!(after.get(k), Some(bytes), "'{k}' changed");
    }
    assert_eq!(
        String::from_utf8_lossy(&after["deployments/chat-model-x/deployment.yaml"]),
        v["draft"].as_str().unwrap(),
        "the file is the draft"
    );
    // Laid into the catalogue, the draft checks clean, and no row names it.
    // (The tree's own notes — a research package waiting for a token, the
    // demand files `.pactignore` leaves out — are said either way.)
    let checked = check_with(&["--deny-warnings"], &dst);
    assert!(checked.ok, "{}", checked.stdout);
    assert!(checked.told.iter().all(|(s, _)| s == "note"), "{}", checked.stdout);
    let catalog = std::fs::read_to_string(dst.join("catalog.yaml")).unwrap();
    assert!(!catalog.contains("deployment: chat-model-x"), "no row's `served-by` names the draft");
}

#[test]
fn to_never_writes_over_a_deployment() {
    let dst = copy();
    let to = dst.join("deployments/chat-x-a");
    let before = std::fs::read(to.join("deployment.yaml")).unwrap();
    let r = plan(&dst, &["--demand", &dst.join("demand.json").to_string_lossy(), "--to", &to.to_string_lossy()]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert_eq!(r.count("cli/a-draft-over-a-file"), 1, "{}", r.stderr);
    assert_eq!(std::fs::read(to.join("deployment.yaml")).unwrap(), before);
}

#[test]
fn a_misused_command_says_what_it_needs() {
    let r = plan(tree("serving-plan"), &[]);
    assert_eq!(r.code, 2);
    assert_eq!(r.count("cli/a-plan-with-no-demand"), 1, "{}", r.stderr);
    let r = plan(tree("serving-plan"), &["--demand", DEMAND, "--prefer", "quickest"]);
    assert_eq!(r.code, 2);
    assert_eq!(r.count("cli/a-preference-that-does-not-read"), 1, "{}", r.stderr);
    let r = plan(tree("serving-plan").join("deployments/chat-x-a"), &["--demand", DEMAND]);
    assert_eq!(r.code, 2);
    assert_eq!(r.count("cli/not-a-catalogue"), 1, "{}", r.stderr);
    let r = plan(tree("serving-plan"), &["--demand", DEMAND, "--model", "no-such-row"]);
    assert_eq!(r.code, 1);
    assert_eq!(r.count("plan/a-model-the-catalogue-has-no-row-for"), 1, "{}", r.stderr);
}
