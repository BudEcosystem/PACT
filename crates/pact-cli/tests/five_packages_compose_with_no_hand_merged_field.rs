//! **Five packages compose with no field merged by hand** (docs/102 §5.2,
//! acceptance test 4).
//!
//! A deployment built from packages writes only what they leave open: their
//! `fill-in:` places, their `decided:` paths, and keys none of them sets. The
//! merge (`pact_loader::serving::resolve`) lays the packages down in `uses:`
//! order — roles bound to the deployment's pools, keyed lists merged item by
//! item on the keys `spec/schema.yaml` gives them — and then the deployment's
//! own lines. So the fixture `tests/trees/serving-five-packages` uses five packages
//! (`split`, `experts`, `tiers`, `drafts`, `graphs`), each also checked alone
//! in its own `fixtures/alone`, and its deployment file holds not one key a
//! package also sets.
//!
//! When the worked catalogue `examples/serving` has a deployment of its own
//! that uses five packages, it is held to the same two things here: nothing
//! of the package rules is refused, and no key is merged by hand.
//!
//! The hole, measured before: the first merge let the deployment's line
//! win over any package's (`pools.writers.runs: [write-output]` written again
//! loaded clean), so "no hand-merged field" was a convention nothing held.
//!
//! Mutation, measured: make `Merge::overwrite` in `serving/resolve.rs` accept
//! every write (`*into = from.clone(); return;` first) and
//! `a_deployment_that_writes_a_package_key_is_refused` fails — the copy loads
//! clean.

mod serving_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pact_doc::{Node, Value};
use serving_support::{assert_clean, assert_refused, check, check_with, edited, repo, tree};

const TREE: &str = "serving-five-packages";
const COMPOSITE: &str = "deployments/composite/deployment.yaml";

fn yaml(path: &Path) -> Node {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    pact_doc::parse_yaml(&text, camino::Utf8Path::new("x.yaml")).unwrap()
}

/// Every leaf a document writes, as a dotted path; a list is one leaf.
fn leaves(node: &Node, prefix: &str, roles: &BTreeMap<String, Vec<String>>, out: &mut BTreeSet<String>) {
    match &node.value {
        Value::Map(map) if !map.is_empty() => {
            for (key, entry) in map {
                let names = roles.get(key).cloned().unwrap_or_else(|| vec![key.clone()]);
                for name in names {
                    let path = if prefix.is_empty() { name } else { format!("{prefix}.{name}") };
                    leaves(&entry.node, &path, roles, out);
                }
            }
        }
        _ if !prefix.is_empty() => {
            out.insert(prefix.to_string());
        }
        _ => {}
    }
}

fn words(node: Option<&Node>) -> Vec<String> {
    match node.map(|n| &n.value) {
        Some(Value::List(items)) => items.iter().filter_map(|i| i.as_str().map(str::to_string)).collect(),
        Some(Value::Str(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// The keys a deployment file writes that one of the packages it uses also
/// sets in its `shape:`, with the package's roles bound.
fn hand_merged(catalogue: &Path, deployment: &Path) -> Vec<String> {
    let d = yaml(deployment);
    let mut own = BTreeSet::new();
    leaves(&d, "", &BTreeMap::new(), &mut own);
    let mut clashes = Vec::new();
    for line in d.get("uses").and_then(Node::as_list).into_iter().flatten() {
        let name = line.get("package").and_then(Node::as_str).unwrap().to_string();
        let version = match &line.get("version").unwrap().value {
            Value::Int(i) => i.to_string(),
            Value::Str(s) => s.clone(),
            other => panic!("version {other:?}"),
        };
        let package = yaml(&catalogue.join(format!("packages/{name}/{version}/package.yaml")));
        let roles: BTreeMap<String, Vec<String>> = line
            .get("roles")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
            .map(|(k, e)| (k.clone(), words(Some(&e.node))))
            .collect();
        let mut set = BTreeSet::new();
        leaves(package.get("shape").unwrap(), "", &roles, &mut set);
        clashes.extend(own.intersection(&set).map(|p| format!("{name}@{version}: {p}")));
    }
    clashes
}

#[test]
fn the_composite_and_every_package_alone_check_clean() {
    let out = check_with(&["--deny-warnings"], tree(TREE));
    assert_clean(&out);
    for package in ["split", "experts", "tiers", "drafts", "graphs"] {
        assert!(
            tree(TREE).join(format!("packages/{package}/1/fixtures/alone/deployment.yaml")).is_file(),
            "{package} is checked alone in its own fixture"
        );
    }
    let uses = yaml(&tree(TREE).join(COMPOSITE));
    assert_eq!(uses.get("uses").and_then(Node::as_list).map(<[Node]>::len), Some(5));
}

#[test]
fn the_composite_writes_no_key_a_package_sets() {
    let clashes = hand_merged(&tree(TREE), &tree(TREE).join(COMPOSITE));
    assert!(clashes.is_empty(), "merged by hand: {clashes:?}");
}

#[test]
fn a_deployment_that_writes_a_package_key_is_refused() {
    // `split` sets `pools.writers.runs`; the deployment writes it again, equal.
    let copy = edited(
        TREE,
        COMPOSITE,
        "    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
        "    runs: [write-output]\n    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
    );
    assert_refused(&check(&copy), "serving/a-package-field-written-outside-fill-in");
    assert!(!hand_merged(Path::new(&copy), &Path::new(&copy).join(COMPOSITE)).is_empty());
}

/// The worked catalogue's own composite, once it has one: any deployment of
/// `examples/serving` that uses five packages.
#[test]
fn the_worked_catalogues_composite_merges_nothing_by_hand() {
    let catalogue = repo().join("examples/serving");
    let Ok(folders) = std::fs::read_dir(catalogue.join("deployments")) else {
        return; // not written yet
    };
    let composites: Vec<_> = folders
        .flatten()
        .map(|e| e.path().join("deployment.yaml"))
        .filter(|p| p.is_file())
        .filter(|p| yaml(p).get("uses").and_then(Node::as_list).is_some_and(|u| u.len() >= 5))
        .collect();
    if composites.is_empty() {
        return;
    }
    let out = check(&catalogue);
    for rule in [
        "serving/two-packages-set-one-field",
        "serving/a-package-field-written-outside-fill-in",
        "serving/a-package-left-unfilled",
        "serving/a-must-hold-atom-failed",
        "serving/a-pinned-package-that-changed",
    ] {
        assert_eq!(out.count(rule), 0, "{rule}:\n{}", out.stdout);
    }
    for composite in composites {
        let clashes = hand_merged(&catalogue, &composite);
        assert!(clashes.is_empty(), "{}: merged by hand: {clashes:?}", composite.display());
    }
}
