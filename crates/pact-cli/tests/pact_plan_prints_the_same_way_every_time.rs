//! `pact plan` prints the same bytes every time, from wherever the
//! catalogue is (plan §2.4: candidates sorted by package, version, engine,
//! cluster, class and layout, ties by that key; no hash or filesystem
//! order). On `tests/trees/serving-plan` and a copy of it elsewhere.
//!
//! Mutation, measured: sorting the considered by engine before package
//! fails `the_considered_are_sorted_by_their_key` (removing the sort alone
//! survives: the candidates are composed in the key's order already);
//! printing the catalogue's path in the text fails
//! `a_copy_elsewhere_prints_the_same`.

mod serving_support;

use serving_support::*;

const DEMAND: &str = "tests/trees/serving-plan/demand.json";

#[test]
fn twice_is_the_same() {
    for prefer in ["cheapest", "fastest", "balanced"] {
        for json in [false, true] {
            let mut args = vec!["--demand", DEMAND, "--prefer", prefer];
            if json {
                args.push("--json");
            }
            let a = plan(tree("serving-plan"), &args);
            let b = plan(tree("serving-plan"), &args);
            assert_eq!(a.code, 0, "{}", a.stderr);
            assert_eq!(a.stdout, b.stdout, "prefer {prefer}, json {json}");
        }
    }
}

#[test]
fn a_copy_elsewhere_prints_the_same() {
    let dst = fresh("plan-elsewhere");
    copy_tree(&tree("serving-plan"), &dst);
    for args in [vec!["--demand", DEMAND], vec!["--demand", DEMAND, "--json"]] {
        let here = plan(tree("serving-plan"), &args);
        let there = plan(&dst, &args);
        assert_eq!(here.stdout, there.stdout);
    }
}

#[test]
fn the_considered_are_sorted_by_their_key() {
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--json"]).json();
    let keys: Vec<(String, String, String, String, i64)> = v["considered"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["package"].as_str().unwrap().to_string(),
                c["engine"].as_str().unwrap().to_string(),
                c["cluster"].as_str().unwrap().to_string(),
                c["class"].as_str().unwrap().to_string(),
                c["layout"]["tp"].as_i64().unwrap_or(0),
            )
        })
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
    assert_eq!(keys.first().map(|k| k.0.as_str()), Some("far-split@1"));
}
