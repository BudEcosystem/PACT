//! The static half of the planner's rules (`pact_loader::serving::revision`,
//! docs/102 §8.2–§8.5): what `pact check` says of a revision's own plan
//! before anything runs. `tests/trees/serving-live`'s r13 writes every field
//! the rules read, and checks clean; each test changes one line of it.
//!
//! Mutation, measured (each by hand on `revision.rs`, then restored):
//! accepting a ramp that does not end at 1 fails `a_ramp_climbs_to_one`;
//! dropping the measured values from the words a key may be refuses r13's
//! own `error-rate` and fails `the_fixture_is_clean`; reading `kept: yes`
//! over any promise word (not only those the deployment promises) fails
//! `a_hold_names_a_value_that_can_be_known`.

mod support;

use support::*;

const FILE: &str = "deployments/chat-live/deployment.yaml";

fn rules(changes: &[(&str, &str)]) -> Vec<(String, String)> {
    let edits: Vec<(&str, &str, &str)> = changes.iter().map(|(from, to)| (FILE, *from, *to)).collect();
    let root = overlay("serving-live", &edits);
    let c = checked(&root);
    c.diags
        .items()
        .iter()
        .filter(|d| d.span.file.as_str().contains("deployments/chat-live/"))
        .map(|d| (d.rule.to_string(), format!("{:?}", d.severity)))
        .collect()
}

fn says(changes: &[(&str, &str)], rule: &str) {
    let r = rules(changes);
    assert!(r.iter().any(|(x, _)| x == rule), "{changes:?} → {r:?}");
}

#[test]
fn the_fixture_is_clean() {
    assert_eq!(rules(&[]), Vec::<(String, String)>::new());
}

#[test]
fn a_ramp_climbs_to_one() {
    says(&[("ramp: [0.01, 0.1, 0.5, 1]", "ramp: [0.5, 0.1, 1]")], "serving/a-ramp-that-does-not-climb");
    says(&[("ramp: [0.01, 0.1, 0.5, 1]", "ramp: [0.1, 0.5]")], "serving/a-ramp-that-does-not-climb");
    says(&[("ramp: [0.01, 0.1, 0.5, 1]", "ramp: [0, 1]")], "serving/a-ramp-that-does-not-climb");
}

#[test]
fn samples_with_no_condition_are_a_warning() {
    let r = rules(&[(
        "  holds-if:\n    error-rate: {over: 10m, statistic: share, less-than: 1%}\n    first-reply-within: {statistic: percentile, at: p95, kept: yes}\n",
        "",
    )]);
    assert!(r.iter().any(|(rule, sev)| rule == "serving/samples-with-nothing-to-read" && sev == "Warning"), "{r:?}");
}

#[test]
fn a_restore_reads_as_a_revision_and_its_lock() {
    says(&[("  sessions:", "  restores: r12\n  sessions:")], "serving/a-restore-that-does-not-read");
    let digest = "0123456789abcdef".repeat(4);
    let fine = rules(&[("  sessions:", &format!("  restores: \"3f2a9c1b7d4e@sha256:{digest}\"\n  sessions:"))]);
    assert!(fine.iter().all(|(r, _)| r != "serving/a-restore-that-does-not-read"), "{fine:?}");
}

#[test]
fn a_hold_names_a_value_that_can_be_known() {
    says(&[("    error-rate: {", "    colour: {")], "serving/a-hold-on-an-unknown-value");
    says(&[("  first-reply-within: 1s\n", "")], "serving/a-hold-on-an-unknown-value");
    let metric = rules(&[("    error-rate: {over: 10m, statistic: share, less-than: 1%}", "    queue-depth: {statistic: mean, less-than: \"40\"}")]);
    assert!(metric.is_empty(), "a metric the engine lists: {metric:?}");
}

#[test]
fn a_hold_condition_reads() {
    says(&[("less-than: 1%", "less-than: low")], "serving/a-hold-condition-that-does-not-read");
    says(&[("statistic: percentile, at: p95, kept: yes", "statistic: percentile, kept: yes")], "serving/a-hold-condition-that-does-not-read");
    says(&[("statistic: share, less-than: 1%", "statistic: share, at: p95, less-than: 1%")], "serving/a-hold-condition-that-does-not-read");
}
