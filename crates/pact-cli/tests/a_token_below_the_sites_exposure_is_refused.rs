//! Docs/102 §4.5, §6.2: every token says how far it is from a stable release
//! (`exposure:` — `stable`, `dev-flag`, `plugin`, `internal-hook`,
//! `deprecated`), and a site may refuse any level below `stable`. The cluster
//! names its site profile (`profile:`), a record under `records/profiles/`
//! whose `refuses-exposure:` lists what the site will not run; a token in use
//! at one of those levels is `serving/a-token-at-an-exposure-this-site-refuses`.
//!
//! The hole: `refuses-exposure:` and `profile:` were declared and read by
//! nothing, so a site that refuses developer flags ran one. Measured before these checks:
//! every mutation here printed `OK`.
//!
//! Mutation, measured: making `refuse_exposure` return at once fails the two
//! refusal tests; treating an unwritten exposure as `plugin` for a plugin's
//! token fails `a_plugins_token_is_at_exposure_plugin`; skipping the profile
//! name check fails `a_profile_that_does_not_exist_is_a_name_for_nothing`.

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";
const ENGINE: &str = "engines/token-engine.yaml";
const PROFILE: &str = "records/profiles/site-b.yaml";
const CLUSTER: &str = "clusters/site-b/cluster.yaml";
const EXPOSURE: &str = "serving/a-token-at-an-exposure-this-site-refuses";

const DEV_FLAG: (&str, &str, &str) = (
    ENGINE,
    "    name: --max-running\n",
    "    name: --max-running\n    exposure: dev-flag\n",
);

/// Mutation: the setting `batch.max-running`, which `readers` sets, is
/// `exposure: dev-flag`; the profile refuses `dev-flag`.
#[test]
fn a_dev_flag_on_a_site_that_refuses_dev_flags_is_refused_where_it_is_used() {
    let out = check(edited_all(TREE, &[DEV_FLAG]));
    assert_refused(&out, EXPOSURE);
    assert_eq!(out.count(EXPOSURE), 1, "{}", out.stdout);
    assert!(out.stdout.contains("deployment.yaml:15:"), "{}", out.stdout);
    assert!(out.stdout.contains("'site-b'"), "{}", out.stdout);
}

/// Mutation: the profile also refuses `plugin`; `readers` sets
/// `lookahead.depth`, which only the plugin `lookahead` adds, and which writes
/// no `exposure:`.
#[test]
fn a_plugins_token_is_at_exposure_plugin() {
    let out = check(edited(
        TREE,
        PROFILE,
        "refuses-exposure: [dev-flag, internal-hook]",
        "refuses-exposure: [dev-flag, internal-hook, plugin]",
    ));
    assert_refused(&out, EXPOSURE);
    assert!(
        out.stdout.contains("the plugin 'lookahead'"),
        "{}",
        out.stdout
    );
}

/// Mutations: the dev-flag setting, on a site whose profile refuses only
/// `internal-hook`.
#[test]
fn a_level_the_site_allows_is_not_refused() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            DEV_FLAG,
            (
                PROFILE,
                "refuses-exposure: [dev-flag, internal-hook]",
                "refuses-exposure: [internal-hook]",
            ),
        ],
    )));
}

/// Mutations: the dev-flag setting, on a cluster that names no profile.
#[test]
fn a_cluster_with_no_profile_refuses_nothing() {
    assert_clean(&check(edited_all(
        TREE,
        &[DEV_FLAG, (CLUSTER, "profile: site-b\n", "")],
    )));
}

/// Mutation: `profile: site-b` → `profile: site-c`, which no record is.
#[test]
fn a_profile_that_does_not_exist_is_a_name_for_nothing() {
    let out = check(edited_all(
        TREE,
        &[DEV_FLAG, (CLUSTER, "profile: site-b", "profile: site-c")],
    ));
    assert_refused(&out, "serving/a-name-for-nothing");
    assert_eq!(
        out.count(EXPOSURE),
        0,
        "no profile, nothing refused:\n{}",
        out.stdout
    );
    assert!(out.stdout.contains("cluster.yaml:"), "{}", out.stdout);
}

// A hand-off protocol nobody wrote, resolved from the engines' records, is in
// use as much as one written: when every protocol both ends list is at an
// exposure the site refuses, the hand-off is refused; when one is allowed,
// the records resolve that one.
//
// Mutation, measured: in `topology.rs::protocols`, let `allowed` be all of
// `common` and `a_resolved_protocol_at_a_refused_exposure_is_refused` fails.

#[test]
fn a_resolved_protocol_at_a_refused_exposure_is_refused() {
    let out = check(serving_support::edited_example(&[(
        "engines/token-engine-b.yaml",
        "    dispatch: sequential-forward\n",
        "    dispatch: sequential-forward\n    exposure: dev-flag\n",
    ), (
        "engines/token-engine-b.yaml",
        "    dispatch: concurrent-rendezvous\n",
        "    dispatch: concurrent-rendezvous\n    exposure: dev-flag\n",
    )]));
    assert_refused(&out, EXPOSURE);
    assert!(out.stdout.contains("writes no `protocol:`"), "{}", out.stdout);
}

#[test]
fn a_resolved_protocol_with_one_allowed_left_is_clean() {
    let out = check_with(&["--deny-warnings"], serving_support::edited_example(&[(
        "engines/token-engine-b.yaml",
        "    dispatch: sequential-forward\n",
        "    dispatch: sequential-forward\n    exposure: dev-flag\n",
    )]));
    assert_clean(&out);
}
