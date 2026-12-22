//! **Every phase-1 package checks alone, and five compose** (docs/102 §14
//! phase 1, §5.2).
//!
//! Phase 1's fixture is eight architecture packages — `aggregated`,
//! `pd-split`, `wide-ep`, `kv-tiers`, `graph-capture`, `draft-verify`,
//! `staged-diffusion@1` and `streaming-asr` — that "load and check alone,
//! **and as the five-package composite**". They are the packages of the worked
//! catalogue `examples/serving`.
//!
//! Alone: each package is copied into a catalogue that holds the same engines,
//! clusters, records and model rows and NO other package and no deployment,
//! and that catalogue checks clean with warnings denied. A fixture is a
//! deployment like any other, so it is checked, merged and held to every
//! serving rule there.
//!
//! Composed: `deployments/moe-pd` uses exactly `pd-split@2`, `wide-ep@1`,
//! `kv-tiers@1`, `draft-verify@1` and `graph-capture@1`, and writes no key a
//! package sets. The merged document is read from `pact show
//! examples/serving`, and the origin of each of its keys is compared: every key
//! a package's shape sets has that package's value there, every key the
//! deployment file writes has the deployment's value, no key comes from both,
//! and no key comes from neither.
//!
//! The hole, measured before: the eight packages did not exist, and the only
//! composite was the merge's own fixture of five small packages written for the merge,
//! not the docs/102 §5.4 sketches. §2.5 of the plan records that the sketches
//! as written do not compose (`pd-split` and `draft-verify` both set
//! `route.starts-at`; `wide-ep` adds a second writing work to the writing
//! pool).
//!
//! Mutations, measured:
//! - write `runs: [write-answer]` again on moe-pd's `writers` pool (a key
//!   `pd-split@2` sets): [`a_key_a_package_sets_written_again_is_refused_and_caught`]
//!   shows the checker refuses it and [`origins`] names it as written by both;
//! - remove a fill-in from one package's fixture:
//!   [`a_package_alone_with_a_place_left_unfilled_is_refused`] shows the alone
//!   check is refused under `serving/a-package-left-unfilled`.

mod serving_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pact_doc::Node;
use serde_json::Value;
use serving_support::{assert_clean, assert_refused, check, check_with, copy_tree, fresh, pact, repo};

/// The eight packages of phase 1, as `(name, version)`.
const PHASE_1: [(&str, &str); 8] = [
    ("aggregated", "1"),
    ("pd-split", "2"),
    ("wide-ep", "1"),
    ("kv-tiers", "1"),
    ("graph-capture", "1"),
    ("draft-verify", "1"),
    ("staged-diffusion", "1"),
    ("streaming-asr", "1"),
];

/// The five packages of the composite, docs/102 §5.2.
const COMPOSITE: [(&str, &str); 5] = [
    ("pd-split", "2"),
    ("wide-ep", "1"),
    ("kv-tiers", "1"),
    ("draft-verify", "1"),
    ("graph-capture", "1"),
];

const MOE_PD: &str = "deployments/moe-pd/deployment.yaml";

/// The lists whose items merge by key (`keyed-by:` in spec/schema.yaml), and
/// their keys: an item is named by its keys' values joined with `-`.
const KEYED: [(&str, &[&str]); 4] = [
    ("then", &["from", "to"]),
    ("chooses-by", &["scorer"]),
    ("rounds", &["work"]),
    ("changes", &["does"]),
];

fn catalogue() -> PathBuf {
    repo().join("examples/serving")
}

fn yaml(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let node: Node = pact_doc::parse_yaml(&text, camino::Utf8Path::new("x.yaml")).unwrap();
    node.to_json()
}

fn show(path: &Path) -> Value {
    let out = pact().arg("show").arg(path).output().expect("pact runs");
    assert!(out.status.success(), "pact show failed:\n{}", String::from_utf8_lossy(&out.stdout));
    serde_json::from_slice(&out.stdout).expect("pact show prints JSON")
}

fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(items) => items.iter().filter_map(|i| i.as_str().map(str::to_string)).collect(),
        Value::String(s) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// A role binding: role → the names it stands for.
type Roles = BTreeMap<String, Vec<String>>;

/// The maps whose keys may be roles: a pool's name, a work's name. Anywhere
/// else a key is a field's own name, never a role (`home: home`).
const NAMED_BY_ROLES: [&str; 2] = ["pools", "work"];

/// `value` with its roles bound: a key of a pool or work map that is a role
/// becomes one key per name, a string value that is a role becomes its first
/// name, and a list item that is a role becomes one item per name.
fn bind(value: &Value, roles: &Roles) -> Value {
    bind_under(value, roles, "")
}

fn bind_under(value: &Value, roles: &Roles, parent: &str) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                let names = match roles.get(k) {
                    Some(names) if NAMED_BY_ROLES.contains(&parent) => names.clone(),
                    _ => vec![k.clone()],
                };
                for name in names {
                    out.insert(name, bind_under(v, roles, k));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .flat_map(|i| match i.as_str().and_then(|s| roles.get(s)) {
                    Some(names) => names.iter().map(|n| Value::String(n.clone())).collect(),
                    None => vec![bind_under(i, roles, "")],
                })
                .collect(),
        ),
        Value::String(s) => roles
            .get(s)
            .and_then(|n| n.first())
            .map_or_else(|| value.clone(), |n| Value::String(n.clone())),
        other => other.clone(),
    }
}

/// A dotted path with its roles bound: a segment after `pools` or `work`
/// that is a role becomes one path per name.
fn bind_path(path: &str, roles: &Roles) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut parent = "";
    for seg in path.split('.') {
        let names = match roles.get(seg) {
            Some(names) if NAMED_BY_ROLES.contains(&parent) => names.clone(),
            _ => vec![seg.to_string()],
        };
        parent = seg;
        out = out
            .iter()
            .flat_map(|p| {
                names
                    .iter()
                    .map(move |n| if p.is_empty() { n.clone() } else { format!("{p}.{n}") })
            })
            .collect();
    }
    out
}

/// Every leaf of `value` as `dotted path → value`. Keyed lists are walked item
/// by item; any other list is one leaf.
fn leaves(value: &Value, prefix: &str, field: &str, out: &mut BTreeMap<String, Value>) {
    let join = |k: &str| if prefix.is_empty() { k.to_string() } else { format!("{prefix}.{k}") };
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                leaves(v, &join(k), k, out);
            }
        }
        Value::Array(items) if KEYED.iter().any(|(f, _)| *f == field) && items.iter().all(Value::is_object) => {
            let keys = KEYED.iter().find(|(f, _)| *f == field).map(|(_, k)| *k).unwrap_or(&[]);
            for item in items {
                let name: Vec<String> = keys
                    .iter()
                    .map(|k| item.get(*k).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default())
                    .collect();
                leaves(item, &join(&name.join("-")), "", out);
            }
        }
        _ if !prefix.is_empty() => {
            out.insert(prefix.to_string(), value.clone());
        }
        _ => {}
    }
}

/// Numbers compare by value whatever way they were written (`4` and `4.0`).
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => a == b,
    }
}

/// Where each key of a merged deployment came from.
struct Origins {
    /// `path → [package@version, …]` for every leaf a package's shape or
    /// `decided:` sets, with roles bound.
    packages: BTreeMap<String, Vec<String>>,
    /// Every leaf the deployment file itself writes (`uses:` aside).
    own: BTreeSet<String>,
    /// The fill-in paths of the packages used, roles bound.
    fill_ins: BTreeSet<String>,
    /// Disagreements: each a sentence.
    faults: Vec<String>,
}

/// Compare the merged deployment `merged` (from `pact show`) with the
/// deployment file and the packages it uses, key by key.
fn origins(catalogue: &Path, file: &str, merged: &Value) -> Origins {
    let written = yaml(&catalogue.join(file));
    let mut o = Origins { packages: BTreeMap::new(), own: BTreeSet::new(), fill_ins: BTreeSet::new(), faults: Vec::new() };
    let mut merged_leaves = BTreeMap::new();
    leaves(merged, "", "", &mut merged_leaves);
    merged_leaves.retain(|k, _| !k.starts_with("uses."));

    let mut expected: BTreeMap<String, Value> = BTreeMap::new();
    for line in written["uses"].as_array().into_iter().flatten() {
        let name = line["package"].as_str().unwrap().to_string();
        let version = line["version"].as_str().map_or_else(|| line["version"].to_string(), str::to_string);
        let roles: Roles = line["roles"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), strings(v)))
            .collect();
        let package = yaml(&catalogue.join(format!("packages/{name}/{version}/package.yaml")));
        let mut set = BTreeMap::new();
        leaves(&bind(&package["shape"], &roles), "", "", &mut set);
        let mut decided = serde_json::Map::new();
        for (path, entry) in package["decided"].as_object().into_iter().flatten() {
            for p in bind_path(path, &roles) {
                decided.insert(p, bind(entry, &roles));
            }
        }
        let mut wrapped = serde_json::Map::new();
        wrapped.insert("decided".into(), Value::Object(decided));
        leaves(&Value::Object(wrapped), "", "", &mut set);
        for f in package["fill-in"].as_array().into_iter().flatten() {
            o.fill_ins.extend(bind_path(f["path"].as_str().unwrap(), &roles));
        }
        for (path, value) in set {
            if let Some(earlier) = expected.get(&path)
                && !same(earlier, &value)
            {
                o.faults.push(format!("{path}: two packages set it to {earlier} and {value}"));
            }
            o.packages.entry(path.clone()).or_default().push(format!("{name}@{version}"));
            expected.insert(path, value);
        }
    }

    let mut own = BTreeMap::new();
    leaves(&written, "", "", &mut own);
    own.retain(|k, _| !k.starts_with("uses."));
    for (path, value) in &own {
        o.own.insert(path.clone());
        if let Some(by) = o.packages.get(path) {
            o.faults.push(format!("{path}: written by the deployment and set by {}", by.join(", ")));
        }
        expected.insert(path.clone(), value.clone());
    }

    for (path, value) in &expected {
        match merged_leaves.get(path) {
            Some(got) if same(got, value) => {}
            Some(got) => o.faults.push(format!("{path}: merged as {got}, its writer says {value}")),
            None => o.faults.push(format!("{path}: written, and not in the merged deployment")),
        }
    }
    for path in merged_leaves.keys() {
        if !expected.contains_key(path) {
            o.faults.push(format!("{path}: in the merged deployment, and written by no package and not by the deployment"));
        }
    }
    o
}

/// The catalogue with only `keep` of its packages, no deployment and no
/// measurement, and rows served by no deployment.
fn alone(keep: (&str, &str)) -> PathBuf {
    let copy = fresh(&format!("serving-alone-{}", keep.0));
    copy_tree(&catalogue(), &copy);
    std::fs::remove_dir_all(copy.join("deployments")).unwrap();
    std::fs::remove_dir_all(copy.join("measurements")).unwrap();
    for entry in std::fs::read_dir(copy.join("packages")).unwrap().flatten() {
        if entry.file_name().to_string_lossy() != keep.0 {
            std::fs::remove_dir_all(entry.path()).unwrap();
        }
    }
    let rows = std::fs::read_to_string(copy.join("catalog.yaml")).unwrap();
    let rows: String = rows
        .lines()
        .filter(|l| !l.trim().starts_with("deployment:"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(copy.join("catalog.yaml"), rows).unwrap();
    copy
}

fn fixtures_of(root: &Path, (name, version): (&str, &str)) -> Vec<String> {
    let dir = root.join(format!("packages/{name}/{version}/fixtures"));
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
        .filter(|e| e.path().join("deployment.yaml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// The packages later phases put beside the eight of phase 1, each named so
/// that a package nobody named is still caught: phase 5's served forms of an
/// agent's loop and phase 6's research arrangements (docs/102 §5.4). The
/// last column is where its fixture lives when the worked catalogue cannot
/// hold it: the two vote packages need an operator engine this catalogue
/// does not record, so their fixtures are the pushdown tree's deployments.
const LATER: [(&str, &str, &str, Option<&str>); 4] = [
    ("served-vote", "1", "phase 5", Some("tests/trees/serving-pushdown/deployments/votes")),
    ("confidence-vote", "1", "phase 5", Some("tests/trees/serving-pushdown/deployments/confidence-threshold")),
    ("afd-split", "1", "phase 6", None),
    ("elastic-ep", "1", "phase 6", None),
];

/// Mutation, measured: a package folder no list names (or a later package
/// left out of [`LATER`]) fails the set comparison; a later package with no
/// fixture under `fixtures/`, or an outside fixture that does not use it,
/// fails its fixture assertion.
#[test]
fn the_worked_catalogue_holds_the_eight_phase_1_packages_each_with_a_fixture() {
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(catalogue().join("packages")).unwrap().flatten() {
        for version in std::fs::read_dir(entry.path()).unwrap().flatten() {
            if version.path().join("package.yaml").is_file() {
                found.insert(format!(
                    "{}@{}",
                    entry.file_name().to_string_lossy(),
                    version.file_name().to_string_lossy()
                ));
            }
        }
    }
    let mut wanted: BTreeSet<String> = PHASE_1.iter().map(|(n, v)| format!("{n}@{v}")).collect();
    wanted.extend(LATER.iter().map(|(n, v, _, _)| format!("{n}@{v}")));
    assert_eq!(found, wanted, "examples/serving/packages holds the eight packages of phase 1 and the later phases' named ones");
    for package in PHASE_1 {
        assert!(!fixtures_of(&catalogue(), package).is_empty(), "{}@{} has no fixture", package.0, package.1);
    }
    for (name, version, phase, outside) in LATER {
        match outside {
            None => assert!(!fixtures_of(&catalogue(), (name, version)).is_empty(), "{name}@{version} ({phase}) has no fixture"),
            Some(dir) => {
                let text = std::fs::read_to_string(repo().join(dir).join("deployment.yaml")).unwrap_or_else(|e| panic!("{dir}: {e}"));
                assert!(
                    text.contains(&format!("package: {name}, version: {version},")),
                    "{name}@{version} ({phase}): its fixture {dir} does not use it"
                );
            }
        }
    }
}

#[test]
fn every_phase_1_package_checks_alone_with_its_fixtures() {
    for package in PHASE_1 {
        let copy = alone(package);
        let out = check_with(&["--deny-warnings"], &copy);
        assert!(
            out.ok && out.told.is_empty(),
            "{}@{} alone, with its fixtures, must check clean; it said {:?}:\n{}",
            package.0,
            package.1,
            out.told,
            out.stdout
        );
        // The fixtures were merged and checked, not skipped.
        let shown = show(&copy);
        for fixture in fixtures_of(&copy, package) {
            let merged = &shown["packages"][package.0][package.1]["fixtures"][&fixture];
            assert!(
                merged["route"]["starts-at"].is_string() && merged["pools"].is_object(),
                "{}@{}'s fixture {fixture} was not merged into a whole deployment: {merged}",
                package.0,
                package.1
            );
        }
    }
}

#[test]
fn moe_pd_uses_exactly_the_five_packages_of_the_composite() {
    let written = yaml(&catalogue().join(MOE_PD));
    let used: BTreeSet<String> = written["uses"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| format!("{}@{}", u["package"].as_str().unwrap(), u["version"].as_str().map_or_else(|| u["version"].to_string(), str::to_string)))
        .collect();
    let wanted: BTreeSet<String> = COMPOSITE.iter().map(|(n, v)| format!("{n}@{v}")).collect();
    assert_eq!(used, wanted);
    assert_eq!(written["uses"].as_array().map(Vec::len), Some(5), "each package used once");
}

#[test]
fn every_key_of_moe_pd_comes_from_one_package_or_from_the_deployment_never_both() {
    let catalogue = catalogue();
    assert_clean(&check_with(&["--deny-warnings"], &catalogue));
    let shown = show(&catalogue);
    let merged = &shown["deployments"]["moe-pd"];
    let o = origins(&catalogue, MOE_PD, merged);
    assert!(o.faults.is_empty(), "moe-pd, key by key:\n  {}", o.faults.join("\n  "));

    // Every package contributes, and the deployment writes only what they
    // leave open: fill-in places, decided values, and keys none of them sets.
    for (name, version) in COMPOSITE {
        let tag = format!("{name}@{version}");
        let package = yaml(&catalogue.join(format!("packages/{name}/{version}/package.yaml")));
        let sets = o.packages.values().any(|by| by.contains(&tag));
        let leaves_open = package["fill-in"].as_array().is_some_and(|f| !f.is_empty());
        assert!(sets || leaves_open, "{tag} neither sets a key of moe-pd nor leaves one to fill in");
    }
    let filled: Vec<&String> = o
        .own
        .iter()
        .filter(|p| o.fill_ins.iter().any(|f| *p == f || p.starts_with(&format!("{f}."))))
        .collect();
    assert!(!filled.is_empty(), "moe-pd fills in no place a package leaves open");
    for fill in &o.fill_ins {
        let needed_when = fill.ends_with(".draft-model") || fill.contains(".modes.") || fill.ends_with(".store");
        if needed_when {
            continue; // conditional places; the checker decides them
        }
        assert!(
            o.own.iter().any(|p| p == fill || p.starts_with(&format!("{fill}."))),
            "moe-pd leaves the place `{fill}` unfilled"
        );
    }
}

#[test]
fn a_key_a_package_sets_written_again_is_refused_and_caught() {
    let copy = fresh("serving-moe-pd-hand-merged");
    copy_tree(&catalogue(), &copy);
    let file = copy.join(MOE_PD);
    let text = std::fs::read_to_string(&file).unwrap();
    let from = "  writers:\n    engine: token-engine-b\n";
    assert!(text.contains(from), "moe-pd drifted: {from:?}");
    std::fs::write(&file, text.replacen(from, &format!("{from}    runs: [write-answer]\n"), 1)).unwrap();

    assert_refused(&check(&copy), "serving/a-package-field-written-outside-fill-in");
    // A refused catalogue is not shown; the merged document of the clean one
    // stands in, and the clash is found from the two writers alone.
    let o = origins(&copy, MOE_PD, &show(&catalogue())["deployments"]["moe-pd"]);
    assert!(
        o.faults.iter().any(|f| f.starts_with("pools.writers.runs: written by the deployment and set by pd-split@2")),
        "the comparison of origins names the key written twice: {:?}",
        o.faults
    );
}

#[test]
fn a_package_alone_with_a_place_left_unfilled_is_refused() {
    let copy = alone(("graph-capture", "1"));
    let file = copy.join("packages/graph-capture/1/fixtures/one-pool/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    let from = "      compile.capture-sizes: \"1, 2, 4, 8\"\n";
    assert!(text.contains(from), "graph-capture's fixture drifted");
    std::fs::write(&file, text.replacen(from, "", 1)).unwrap();
    assert_refused(&check(&copy), "serving/a-package-left-unfilled");
}

#[test]
fn the_documents_are_read_the_same_way_pact_reads_them() {
    // A guard on this file's own reader: a package file parsed here and the
    // same package in `pact show` agree, so the comparison above compares like
    // with like.
    let shown = show(&catalogue());
    for (name, version) in PHASE_1 {
        let here = yaml(&catalogue().join(format!("packages/{name}/{version}/package.yaml")));
        let there = &shown["packages"][name][version];
        let mut a = BTreeMap::new();
        let mut b = BTreeMap::new();
        leaves(&here["shape"], "", "", &mut a);
        leaves(&there["shape"], "", "", &mut b);
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "{name}@{version}");
    }
}
