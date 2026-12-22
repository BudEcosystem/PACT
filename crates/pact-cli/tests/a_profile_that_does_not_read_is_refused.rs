//! **A profile that does not read is refused** (docs/102 §7.1 rows L5–L6;
//! plan D10, §3.4).
//!
//! A profile (`pact ir --profile <file>`) is run-time state, read strictly
//! like a trace, an observed state or a `describe`: JSON or YAML, kebab-case
//! keys, `profile-version: 1`, the deployment, what observed it (`source:`
//! with `harness` and `sample-size`), and per pool its engine and what was
//! observed. A key it does not know, a version this `pact` does not read, a
//! missing source, a kernel share outside 0–1 or a file that is not JSON or
//! YAML is one diagnostic, `cli/a-profile-that-does-not-read`, on stderr; the
//! command prints nothing and exits 1 — a profile half read would put a
//! guess at L5 or L6.
//!
//! Needs slice S1's `pact ir` (which reads `--profile` through
//! `pact_ir::profile::read`).
//!
//! Mutation, measured: dropping `deny_unknown_fields` from the profile's
//! pool entry fails `a_key_the_format_does_not_know_is_refused`; accepting a
//! share above 1 fails `a_kernel_share_above_one_is_refused`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const TREE: &str = "serving-step-loop";
const RULE: &str = "cli/a-profile-that-does-not-read";

fn laid() -> PathBuf {
    let dst = fresh(TREE);
    copy_tree(&example(), &dst);
    copy_tree(&tree(TREE), &dst);
    dst
}

/// `pact ir afd-one --profile <the tree's profile with one change>`.
fn with_profile(root: &Path, from: &str, to: &str) -> Run {
    let good = root.join(".profiles/afd-one.yaml");
    let text = std::fs::read_to_string(&good).unwrap();
    let changed = if from.is_empty() { to.to_string() } else {
        assert!(text.contains(from), "the profile drifted: {from:?}");
        text.replacen(from, to, 1)
    };
    let bad = root.join(".profiles/bad.yaml");
    std::fs::write(&bad, changed).unwrap();
    ir(root.join("deployments/afd-one"), &["--json", "--profile", &bad.to_string_lossy()])
}

fn refused(run: &Run) {
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.count(RULE), 1, "{}", run.stderr);
    assert!(run.stdout.trim().is_empty(), "nothing printed: {}", run.stdout);
}

#[test]
fn the_tree_profile_reads() {
    let root = laid();
    let run = with_profile(&root, "taken-at: 1200", "taken-at: 1200");
    assert!(run.ok(), "{}", run.stderr);
    assert_eq!(run.count(RULE), 0);
}

#[test]
fn a_key_the_format_does_not_know_is_refused() {
    let root = laid();
    let run = with_profile(&root, "    engine: step-engine\n", "    engine: step-engine\n    vendor: someone\n");
    refused(&run);
    assert!(run.stderr.contains("vendor"), "it names the key: {}", run.stderr);
}

#[test]
fn a_version_this_pact_does_not_read_is_refused() {
    let root = laid();
    refused(&with_profile(&root, "profile-version: 1", "profile-version: 2"));
}

#[test]
fn a_profile_that_says_nothing_of_what_observed_it_is_refused() {
    let root = laid();
    refused(&with_profile(&root, "source: {harness: profiler-a, sample-size: 12000}\n", ""));
}

#[test]
fn a_kernel_share_above_one_is_refused() {
    let root = laid();
    refused(&with_profile(&root, "share: 0.42", "share: 1.42"));
}

#[test]
fn a_file_that_is_not_json_or_yaml_is_refused() {
    let root = laid();
    refused(&with_profile(&root, "", "{ this is not: [a profile"));
}

/// The reader itself, without the command.
#[test]
fn the_reader_refuses_under_the_same_rule() {
    assert_eq!(pact_ir::profile::DOES_NOT_READ, RULE);
    let d = pact_ir::profile::read("profile-version: 1\ndeployment: d\n", "p.yaml").unwrap_err();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].rule, RULE);
}
