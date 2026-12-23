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

/// `expects.yml` and `expects.json` are the deployment's load too: the one
/// that is there is updated, its `arrivals:` kept. Mutation, measured:
/// looking for `expects.yaml` alone fails this.
#[test]
fn a_load_written_in_another_form_is_updated_where_it_is() {
    for (name, text) in [
        ("expects.yml", "arrivals: {per-second: 7, pattern: poisson}\n"),
        ("expects.json", "{\"arrivals\": {\"per-second\": 7, \"pattern\": \"poisson\"}}\n"),
    ] {
        let dir = edited_example(&[]);
        let folder = Path::new(&dir).join("deployments/chat-a");
        let own = std::fs::read_to_string(folder.join("deployment.yaml")).unwrap();
        let end = own.find("\nexpects:").unwrap() + 1;
        std::fs::write(folder.join("deployment.yaml"), &own[..end]).unwrap();
        std::fs::write(folder.join(name), text).unwrap();
        let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--into", &folder.to_string_lossy()]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(!folder.join("expects.yaml").exists(), "{name}: no second file");
        let wrote = std::fs::read_to_string(folder.join(name)).unwrap();
        assert!(wrote.contains("per-second") && wrote.contains('7') && wrote.contains("requests"), "{name}: {wrote}");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&wrote).is_ok(), name.ends_with("json"));
        assert_clean(&check(&folder));
    }
}

#[test]
fn a_deployment_yml_that_writes_expects_is_refused() {
    let dir = edited_example(&[]);
    let folder = Path::new(&dir).join("deployments/chat-a");
    std::fs::rename(folder.join("deployment.yaml"), folder.join("deployment.yml")).unwrap();
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--into", &folder.to_string_lossy()]);
    assert_eq!(r.code, 1, "{}{}", r.stdout, r.stderr);
    assert!(!folder.join("expects.yaml").exists());
}
