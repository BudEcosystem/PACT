//! `pact demand --into` refuses a deployment whose `deployment.yaml` writes
//! `expects:` itself: the load is derived, and only its `arrivals:` is the
//! host's, so the fix is to move `expects.arrivals` into
//! `deployments/<d>/expects.yaml`. Nothing is written. `--into` with no
//! trace, with several demands, or at a folder that is not a deployment's,
//! is a misuse (exit 2).
//!
//! Mutation, measured: skipping the check writes `expects.yaml` beside a
//! deployment.yaml that has `expects:` (which `pact check` then refuses as
//! `loader/ambiguous-field`) and fails
//! `a_deployment_that_writes_expects_is_refused_and_nothing_is_written`;
//! picking the first demand when there are several fails
//! `several_demands_need_an_agent`; dropping the no-trace check fails
//! `into_needs_a_trace_and_a_deployment`.

mod serving_support;

use std::path::Path;

use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

#[test]
fn a_deployment_that_writes_expects_is_refused_and_nothing_is_written() {
    let dir = edited_example(&[]);
    let target = format!("{dir}/deployments/chat-b-pd");
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--into", &target]);
    assert_eq!(r.code, 1, "{}{}", r.stdout, r.stderr);
    assert_eq!(r.told.iter().filter(|(_, x)| x == "cli/a-demand-written-in-the-deployment").count(), 1, "{}", r.stderr);
    assert!(r.stderr.contains("Move `expects.arrivals` into `deployments/chat-b-pd/expects.yaml`"), "{}", r.stderr);
    assert!(!Path::new(&target).join("expects.yaml").exists(), "nothing is written");
    assert!(r.stdout.is_empty());
}

#[test]
fn several_demands_need_an_agent() {
    let dir = edited_example(&[]);
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--into", &format!("{dir}/deployments/chat-b-pd")]);
    assert_eq!(r.code, 2, "{}", r.stderr);
    assert_eq!(r.told.iter().filter(|(_, x)| x == "cli/into-needs-one-demand").count(), 1, "{}", r.stderr);
}

#[test]
fn into_needs_a_trace_and_a_deployment() {
    let r = run_in(None, &["demand", "examples/refund-desk", "--agent", "refund-desk", "--into", "examples/serving/deployments/chat-a"]);
    assert_eq!(r.code, 2);
    assert_eq!(r.told.iter().filter(|(_, x)| x == "cli/nothing-to-write").count(), 1, "{}", r.stderr);
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--into", "examples/serving"]);
    assert_eq!(r.code, 2);
    assert_eq!(r.told.iter().filter(|(_, x)| x == "cli/into-needs-a-deployment").count(), 1, "{}", r.stderr);
}
