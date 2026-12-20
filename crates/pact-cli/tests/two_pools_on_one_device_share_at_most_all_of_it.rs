//! **Two pools on one device share at most all of it** (docs/101 §4.3, §8.1
//! rule 13).
//!
//! Pools that `shares-devices-with` each other sit on the same devices, so
//! the shares they take (`runs-on.devices[].share`) add up, and may come to
//! no more than one device. How a device is shared (`runs-on.sharing`) has to
//! be a way the cluster lists; a share of a device on a pool that shares with
//! nothing leaves the rest idle. Each is `serving/shares-over-one-device`,
//! decided as the rows of `spec/serving-fit.yaml` `shares:` say (held by a
//! unit test in `serving/fit.rs`).
//!
//! The hole, measured before: two pools at 0.6 of one device each checked
//! clean, as did `sharing: fraction` on a cluster that lists only
//! `exclusive`.
//!
//! Mutation, measured: comparing each pool's share with one device alone
//! (never adding the shares of pools on one device) fails
//! `two_pools_over_one_device_are_refused`.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, tree};

const TREE: &str = "serving-layouts";
const FILE: &str = "deployments/shared/deployment.yaml";
const RULE: &str = "serving/shares-over-one-device";

#[test]
fn half_a_device_each_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn two_pools_over_one_device_are_refused() {
    let said = check(edited(TREE, FILE, "share: 0.5}]", "share: 0.6}]"));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains("take 0.6 + 0.5 = 1.1 of each"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_way_of_sharing_the_cluster_does_not_list_is_refused() {
    let said = check(edited(
        TREE,
        "clusters/site-b/cluster.yaml",
        "sharing: [exclusive, fraction]",
        "sharing: [exclusive]",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout
            .contains("lets a device be shared only by 'exclusive'"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_share_of_a_device_nothing_else_may_use_is_refused() {
    let said = check(edited(
        TREE,
        FILE,
        "      sharing: fraction\n      shares-devices-with: [writers]\n",
        "",
    ));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("shares its devices with nothing"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_share_above_one_device_is_refused() {
    let said = check(edited(TREE, FILE, "share: 0.5}]", "share: 1.5}]"));
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("at most the whole device"),
        "{}",
        said.stdout
    );
}
