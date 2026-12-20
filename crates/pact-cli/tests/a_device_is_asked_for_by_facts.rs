//! **A device is asked for by facts** (docs/102 §6.7, §15 test 32).
//!
//! A device class is a named bundle of facts in the cluster record, and a
//! pool may ask for facts instead of a name (`runs-on.devices[].needs`), so
//! the same deployment runs on another vendor's devices when the facts hold.
//! `memory` and `host-memory` compare as amounts of memory, `kind`,
//! `per-node` and `scale-up` are the class's own, anything else is read from
//! its `facts:`. A class the cluster lacks, or facts no class has, is
//! `serving/a-device-asked-for-that-no-class-has`. Every reading is a row of
//! `spec/serving-fit.yaml` `devices:`, held by a unit test in
//! `serving/fit.rs`.
//!
//! `serving-facts-a` and `serving-facts-b` hold the same catalogue row,
//! engine and deployment byte for byte; their clusters name their one class
//! differently (`gpu-80g`, `accel-96g`) and both have what the pool asks.
//!
//! The hole, measured before: `class:` was never held to the cluster and
//! `needs:` was read by nothing.
//!
//! Mutation, measured: matching devices by name alone (`needs:` read for
//! whether it reads, never held to a class) fails
//! `facts_no_class_has_are_refused_on_both_sites`. And
//! `a_class_by_name_holds_on_one_site_and_not_the_other` shows what the
//! package-level mutation of test 32, naming the class, would cost.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, tree};

const FILE: &str = "deployments/by-facts/deployment.yaml";
const RULE: &str = "serving/a-device-asked-for-that-no-class-has";
const SITES: [&str; 2] = ["serving-facts-a", "serving-facts-b"];

#[test]
fn the_same_deployment_checks_on_both_sites() {
    let read = |site: &str, file: &str| std::fs::read(tree(site).join(file)).unwrap();
    for file in [FILE, "catalog.yaml", "engines/token-engine.yaml"] {
        assert_eq!(read(SITES[0], file), read(SITES[1], file), "{file} differs");
    }
    assert_ne!(
        read(SITES[0], "clusters/site-a/cluster.yaml"),
        read(SITES[1], "clusters/site-a/cluster.yaml")
    );
    for site in SITES {
        assert_clean(&check_with(&["--deny-warnings"], tree(site)));
    }
}

#[test]
fn facts_no_class_has_are_refused_on_both_sites() {
    for site in SITES {
        let said = check(edited(site, FILE, "\">= 80 GB\"", "\">= 160 GB\""));
        assert_refused(&said, RULE);
        assert_eq!(said.count(RULE), 1, "{site}:\n{}", said.stdout);
        assert!(said.stdout.contains("memory >= 160 GB"), "{}", said.stdout);
    }
}

#[test]
fn a_class_by_name_holds_on_one_site_and_not_the_other() {
    let named = |site| {
        check(edited(
            site,
            FILE,
            "- needs: {memory: \">= 80 GB\", scale-up: \">= 4\"}",
            "- {class: gpu-80g}",
        ))
    };
    assert_clean(&named(SITES[0]));
    let said = named(SITES[1]);
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("has no such class; its classes are 'accel-96g'"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_need_that_does_not_read_is_refused() {
    let said = check(edited(SITES[0], FILE, "\">= 80 GB\"", "lots"));
    assert_refused(&said, RULE);
    assert!(said.stdout.contains("does not read"), "{}", said.stdout);
}
