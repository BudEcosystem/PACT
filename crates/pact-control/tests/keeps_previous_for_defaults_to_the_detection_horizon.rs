//! **`keeps-previous-for` defaults to the gate's detection horizon**
//! (docs/102 §8.4: "`keeps-previous-for` defaults to at least the gate's
//! detection horizon (the `holds-if` window plus the slowest online signal),
//! and the mirror keeps the artefacts that long"; §17.12 "recorded as not
//! built").
//!
//! The horizon is the longest `holds-if.over` plus the longest window of an
//! observed sample a hold reads (`change::keep`). r13 of `serving-live`
//! holds `error-rate` over 10m and `first-reply-within` at p95 (any window).
//!
//! - With no sample observed the horizon is 10m — what the ramp's last step
//!   already watched — and the retire of r12 waits no longer (the plan is as
//!   before).
//! - With a `first-reply-within` sample read over 30m it is 40m: the retire
//!   carries `keep-previous(30m)` and `holds` keeps it 30 minutes after the
//!   last shift before the sessions policy is read.
//! - A written `keeps-previous-for` wins over the horizon (1h → 50m left);
//!   written shorter than the longest `over` it is a warning at check,
//!   `serving/a-previous-revision-kept-shorter-than-its-detection`.
//! - With no `holds-if` there is nothing to detect: no default, the retire
//!   waits for sessions only, and the mirror keeps nothing past retirement.
//! - The mirror keeps a retired revision's artefacts for the same default.
//!
//! Mutation, measured (each by hand, then restored):
//! - `keep::keeps_previous_for` returning only what is written (no default):
//!   fails `the_retire_waits_the_horizon_after_the_last_shift` and
//!   `the_mirror_keeps_a_retired_revisions_artefacts_that_long`;
//! - `keep::detection_horizon` leaving out the slowest signal: fails
//!   `the_retire_waits_the_horizon_after_the_last_shift` and
//!   `the_mirror_keeps_a_retired_revisions_artefacts_that_long`;
//! - `keep::after_last_shift` not subtracting what the last step watched:
//!   fails `with_no_signal_the_last_step_has_already_waited` (the retire
//!   waits 10m more), `the_retire_waits_the_horizon_after_the_last_shift`
//!   and `a_written_value_wins_and_below_the_horizon_is_a_warning`;
//! - `holds` ignoring `keep-previous(…)`: fails
//!   `the_retire_waits_the_horizon_after_the_last_shift`;
//! - the warning's comparison reversed (`kept > horizon`): fails
//!   `a_written_value_wins_and_below_the_horizon_is_a_warning`;
//! - a default with no `holds-if` (the horizon `Some(0)`): fails
//!   `with_no_hold_there_is_nothing_to_detect`.

mod plan_live;
mod support;

use std::time::Duration;

use pact_control::bundle::Manifest;
use pact_control::bundle::mirror::{Held, keeps_for, live, retains};
use pact_control::change::holds::holds;
use pact_control::change::keep::KEEP_PREVIOUS;
use pact_control::change::{Advance, OpKind, PlanOp};
use pact_control::observed::{MetricSample, Observed};
use plan_live::*;

const MINUTE: Duration = Duration::from_secs(60);
const KEPT_SHORTER: &str = "serving/a-previous-revision-kept-shorter-than-its-detection";

fn with_signal(mut o: Observed, revision: &str) -> Observed {
    o.metrics.push(MetricSample {
        name: "first-reply-within".into(),
        statistic: "percentile".into(),
        at: Some("p95".into()),
        over: Some("30m".into()),
        value: Some(1.0),
        samples: 900,
        revision: Some(revision.into()),
    });
    o
}

fn retire_of(rev: &mut Rev, observed: &Observed, r12: &str) -> PlanOp {
    let p = plan_of(rev, observed).plan;
    let op = p.ops.iter().find(|o| o.op == OpKind::Retire).unwrap_or_else(|| panic!("{:#}", p.to_json())).clone();
    assert_eq!(op.revision, r12);
    op
}

fn keep_check(op: &PlanOp) -> Option<String> {
    op.checks.iter().find(|c| c.starts_with(KEEP_PREVIOUS)).cloned()
}

#[test]
fn with_no_signal_the_last_step_has_already_waited() {
    let (_root, r12, mut r13) = r12_r13();
    let op = retire_of(&mut r13, &spare(&r12), &r12.short());
    assert_eq!(keep_check(&op), None, "the last step watched the 10m: {:?}", op.checks);
    assert_eq!(holds(&op, &spare(&r12), Duration::ZERO), Advance::Advance);
}

#[test]
fn the_retire_waits_the_horizon_after_the_last_shift() {
    let (_root, r12, mut r13) = r12_r13();
    let observed = with_signal(spare(&r12), &r12.short());
    let op = retire_of(&mut r13, &observed, &r12.short());
    assert_eq!(keep_check(&op).as_deref(), Some("keep-previous(30m)"), "{:?}", op.checks);
    match holds(&op, &observed, 10 * MINUTE) {
        Advance::Hold { why } => assert!(why.contains("kept 30m after the last shift") && why.contains("10m so far"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(holds(&op, &observed, 30 * MINUTE), Advance::Advance, "kept, then retired");
}

#[test]
fn a_written_value_wins_and_below_the_horizon_is_a_warning() {
    let (root, r12, _r13) = r12_r13();
    let with = |line: &str| r13_text().replacen("revision:\n", &format!("revision:\n  keeps-previous-for: {line}\n"), 1);
    let mut hour = compile_as(&root, &with("1h"));
    assert!(!hour.checked.diags.items().iter().any(|d| d.rule == KEPT_SHORTER));
    let op = retire_of(&mut hour, &spare(&r12), &r12.short());
    assert_eq!(keep_check(&op).as_deref(), Some("keep-previous(50m)"), "{:?}", op.checks);

    let mut short = compile_as(&root, &with("5m"));
    let warned: Vec<_> = short.checked.diags.items().iter().filter(|d| d.rule == KEPT_SHORTER).collect();
    assert_eq!(warned.len(), 1, "{}", short.checked.diags.render());
    assert_eq!(warned[0].severity, pact_diag::Severity::Warning);
    assert!(warned[0].message.contains("5m") && warned[0].message.contains("10m"), "{}", warned[0].message);
    let op = retire_of(&mut short, &with_signal(spare(&r12), &r12.short()), &r12.short());
    assert_eq!(keep_check(&op), None, "what is written is what is kept: {:?}", op.checks);
}

#[test]
fn with_no_hold_there_is_nothing_to_detect() {
    let (root, r12, _r13) = r12_r13();
    let text = r13_text()
        .replacen(
            "  holds-if:\n    error-rate: {over: 10m, statistic: share, less-than: 1%}\n    first-reply-within: {statistic: percentile, at: p95, kept: yes}\n",
            "",
            1,
        )
        .replacen("  at-least-samples: 500\n", "", 1);
    let mut bare = compile_as(&root, &text);
    let observed = with_signal(spare(&r12), &r12.short());
    let op = retire_of(&mut bare, &observed, &r12.short());
    assert_eq!(keep_check(&op), None, "{:?}", op.checks);
    let fields = bare.rd.fields.iter().map(|f| (f.path.clone(), f.value.clone())).collect();
    assert_eq!(keeps_for(&fields, &observed.metrics), None);
}

#[test]
fn the_mirror_keeps_a_retired_revisions_artefacts_that_long() {
    let (_root, r12, r13) = r12_r13();
    let fields = r13.rd.fields.iter().map(|f| (f.path.clone(), f.value.clone())).collect();
    let observed = with_signal(spare(&r12), &r12.short());
    let keep = keeps_for(&fields, &observed.metrics);
    assert_eq!(keep, Some(40 * MINUTE), "the horizon: 10m watched plus a 30m signal");
    let m = Manifest {
        deployment: "chat-live".into(),
        lock: r12.lock.digest.clone(),
        artefacts: vec![pact_control::bundle::Artefact {
            kind: "weights".into(),
            name: "w".into(),
            digest: "sha256:w".into(),
            from: "artefacts/w".into(),
        }],
    };
    let held = [Held {
        manifest: &m,
        retired_at: Some(1000),
    }];
    assert!(retains(&live(&held, keep, 1000 + 39 * 60), "sha256:w"), "kept within the horizon");
    assert!(!retains(&live(&held, keep, 1000 + 41 * 60), "sha256:w"), "collected past it");
}
