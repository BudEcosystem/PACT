//! Pushdown's own pieces (docs/101 §7.4; docs/102 §5.4 (9), §7.4 V15; plan
//! of phases 5-6 §4.6, §5): an agent's ceilings are read from its
//! `limits:` by the words of `spec/serving-ir.yaml` `ceilings:`; the meters
//! the walker reports for an attempt are values of that table; a served
//! stage that may call a tool is refused (`serving/a-served-loop-that-calls-tools`,
//! plan §5 "a served stage that calls tools"); a ceiling trips at the same
//! step whichever way it is counted, and never on a meter the served form
//! does not report.
//!
//! Fixtures: `tests/trees/serving-pushdown-desk` (its stage forks and calls
//! no tool) and `examples/kernel/self-consistency` (its attempt stage keeps
//! the shipped loop's `used-a-tool` branch).
//!
//! Mutation, measured: `trips_lowered` ignoring the walk plan's
//! per-attempt meters fails `a_meter_the_walker_does_not_report_never_trips`
//! (measured with the same mutation in the CLI tests). Held by their
//! assertions, not run: `served_loop` refusing nothing
//! (`a_served_stage_that_may_call_a_tool_is_refused`), `ceilings` keeping
//! every `limits:` line (`when-it-runs-out` would appear).

mod support;

use std::collections::BTreeMap;

use pact_control::walker::{self, ForkPlan, WalkPlan};
use pact_ir::ir::{Lowering, Obligation};
use pact_ir::pushdown::{self, AttemptUsage, Ceiling};
use support::*;

#[test]
fn an_agents_ceilings_are_the_tables_words() {
    let ws = workspace("tests/trees/serving-pushdown-desk");
    let got = pushdown::ceilings(&ws, "solver");
    assert_eq!(
        got,
        vec![
            Ceiling { word: "cost-per-request-under".into(), value: "0.01 USD".into() },
            Ceiling { word: "steps-at-most".into(), value: "4".into() },
            Ceiling { word: "tokens-at-most".into(), value: "6000".into() },
        ]
    );
    assert_eq!(pushdown::ceilings(&ws, "nobody"), Vec::new());
}

#[test]
fn every_meter_the_walker_reports_is_a_meter_of_the_table() {
    let table: Vec<String> = pact_ir::ir::ceilings().into_values().collect();
    for m in walker::fork::METERS {
        assert!(table.iter().any(|t| t == m), "{m} is no meter of spec/serving-ir.yaml ceilings: {table:?}");
    }
}

#[test]
fn a_served_stage_that_may_call_a_tool_is_refused() {
    let ws = workspace("examples/kernel/self-consistency");
    let r = pushdown::served_loop(&ws, "solver", "loops.three-independent-tries.steps.attempt");
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!(r[0].rule, pact_loader::serving::pushdown::CALLS_TOOLS);
    let desk = workspace("tests/trees/serving-pushdown-desk");
    assert_eq!(pushdown::served_loop(&desk, "solver", "loops.three-tries.steps.attempt"), Vec::new());
    // A path that names no stage of the workspace is not this rule's.
    assert_eq!(pushdown::served_loop(&desk, "solver", "loops.nothing.steps.attempt"), Vec::new());
}

fn walk(per_attempt: &[&str]) -> WalkPlan {
    let mut hop_fork = ForkPlan {
        step: "d#route/then/a->b".into(),
        work: "b".into(),
        width: walker::Count::Literal(3),
        warmup: walker::Count::Literal(0),
        shares: None,
        lets: Vec::new(),
        cancel: None,
        per_attempt: per_attempt.iter().map(|m| (*m).to_string()).collect(),
    };
    hop_fork.per_attempt.sort();
    WalkPlan {
        deployment: "d".into(),
        revision: "r".into(),
        api: None,
        starts_at: Some("a".into()),
        hops: vec![walker::Hop {
            id: "d#route/then/a->b".into(),
            from_work: "a".into(),
            to_work: "b".into(),
            from_pool: "p".into(),
            to_pool: "p".into(),
            carries: None,
            cadence: "request".into(),
            pairs_within: "revision".into(),
            dispatch: walker::DispatchPlan::Local,
            returns: None,
            bills: None,
            fork: Some(hop_fork),
            join: None,
        }],
        choosers: Vec::new(),
        picker_fallback: None,
        billing: BTreeMap::new(),
        refusals: Vec::new(),
        mirrors: Vec::new(),
        ..WalkPlan::default()
    }
}

#[test]
fn a_meter_the_walker_does_not_report_never_trips() {
    let ceilings = [
        Ceiling { word: "runs-for-at-most".into(), value: "5s".into() },
        Ceiling { word: "tokens-at-most".into(), value: "1000".into() },
    ];
    let usage = vec![AttemptUsage { tokens_in: 300, tokens_out: 300, cost: None, tool_calls: 0, seconds: Some(2.0) }; 3];
    let mut l = Lowering::new("l", "a", vec!["b".into()], Obligation::Approximate);
    l.meters = [("runs-for-at-most", "time"), ("tokens-at-most", "tokens")].iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
    let all = pushdown::trips_lowered(&ceilings, &l, &walk(&["attempts", "time", "tokens"]), &usage);
    assert_eq!(all, pushdown::trips_unlowered(&ceilings, &usage, None));
    assert_eq!(all.iter().map(|t| t.at_attempt).collect::<Vec<_>>(), [Some(2), Some(1)]);
    let no_tokens = pushdown::trips_lowered(&ceilings, &l, &walk(&["attempts", "time"]), &usage);
    assert_eq!(no_tokens.iter().map(|t| t.at_attempt).collect::<Vec<_>>(), [Some(2), None]);
    assert_eq!(pushdown::per_attempt(&walk(&["time", "attempts"])), ["attempts", "time"]);
}
