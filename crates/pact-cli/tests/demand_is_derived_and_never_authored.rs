//! Doc 101 acceptance test 12: a deployment's `expects:` is written by
//! `pact demand` from the workspace and its eval trace, and the volume is
//! flagged as the host's — never invented.
//!
//! `pact demand examples/refund-desk --traces … --agent refund-desk --into
//! <copy>/deployments/chat-b-pd` writes `expects.yaml` beside the
//! deployment: `requests:` and `turns:` measured from the trace, the gap as
//! the p95, `arrivals:` copied from the host's own `expects.yaml` when there
//! is one and otherwise left to the host. Its stdout names the volume as the
//! host's. The written deployment checks clean.
//!
//! Mutation, measured: writing an arrival rate when the host wrote none
//! (`arrivals: {per-second: 1}` in `expects::yaml`) fails
//! `no_arrival_rate_is_ever_written_for_the_host`; dropping the host's
//! `arrivals:` fails `the_hosts_arrivals_are_kept_as_written`; dropping the
//! `volume` line from the text report fails
//! `stdout_names_the_volume_as_the_hosts`.

mod serving_support;

use std::path::Path;

use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

/// A copy of the worked catalogue whose `chat-b-pd` writes no `expects:` in
/// its deployment.yaml, with `expects.yaml` holding `host` when given.
fn catalogue(host: Option<&str>) -> String {
    let dir = fresh("demand-into");
    copy_tree(&example(), &dir);
    let deployment = dir.join("deployments/chat-b-pd/deployment.yaml");
    let text = std::fs::read_to_string(&deployment).unwrap();
    let cut = text.find("\nexpects:\n").expect("chat-b-pd writes its load in deployment.yaml");
    std::fs::write(&deployment, &text[..=cut]).unwrap();
    if let Some(h) = host {
        std::fs::write(dir.join("deployments/chat-b-pd/expects.yaml"), h).unwrap();
    }
    dir.to_string_lossy().into_owned()
}

fn into(dir: &str, json: bool) -> Run {
    let target = format!("{dir}/deployments/chat-b-pd");
    let mut args = vec!["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--into", &target];
    if json {
        args.push("--json");
    }
    run_in(None, &args)
}

fn written(dir: &str) -> String {
    std::fs::read_to_string(Path::new(dir).join("deployments/chat-b-pd/expects.yaml")).unwrap()
}

#[test]
fn requests_and_turns_are_measured_from_the_trace() {
    let dir = catalogue(None);
    let r = into(&dir, false);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let text = written(&dir);
    assert!(text.starts_with("# Written by `pact demand` from refund-desk@sha256:"), "{text}");
    assert!(text.contains(" and 6 runs.\n"), "{text}");
    assert!(text.contains("      text-tokens: {at-least: 4120, typical: 6804, p95: 11732, at-most: 13146}\n"), "{text}");
    assert!(text.contains("      shared-prefix-tokens: {at-least: 3380, typical: 3380, p95: 3380, at-most: 3380}\n"), "{text}");
    assert!(text.contains("turns:\n  per-session: \"4-12\"\n  gap: 45s\n"), "the p95 gap, never the mean: {text}");
    let c = check_with(&["--deny-warnings"], format!("{dir}/deployments/chat-b-pd"));
    assert!(c.ok, "the written load checks clean: {}", c.stdout);
}

#[test]
fn no_arrival_rate_is_ever_written_for_the_host() {
    let dir = catalogue(None);
    assert_eq!(into(&dir, false).code, 0);
    let text = written(&dir);
    let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new("expects.yaml")).expect("it reads as YAML");
    assert!(doc.get("arrivals").is_none(), "an arrival rate was invented: {text}");
    assert!(doc.get("requests").is_some() && doc.get("turns").is_some());
    assert!(text.contains("# arrivals: the host's to write"), "{text}");
}

#[test]
fn the_hosts_arrivals_are_kept_as_written() {
    let dir = catalogue(Some("# The host's volume.\narrivals: {per-second: 20, pattern: poisson}\nrequests: []\n"));
    let r = into(&dir, true);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let text = written(&dir);
    assert_eq!(text.matches("arrivals:").count(), 2, "the header names it once, the host's line once: {text}");
    assert!(text.contains("\narrivals: {per-second: 20, pattern: poisson}\n"), "{text}");
    let json = r.json();
    assert!(json["into"].as_str().unwrap().ends_with("deployments/chat-b-pd/expects.yaml"));
    let c = check_with(&["--deny-warnings"], format!("{dir}/deployments/chat-b-pd"));
    assert!(c.ok, "{}", c.stdout);
}

#[test]
fn stdout_names_the_volume_as_the_hosts() {
    let r = run_in(None, &["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let volume = r.stdout.lines().find(|l| l.trim_start().starts_with("volume")).expect("a volume line");
    assert!(volume.contains("the host's") && volume.contains("never"), "{volume}");
    let json = run_json(&["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk"]);
    assert!(json["volume"].as_str().unwrap().starts_with("the host's"));
    assert_eq!(json["demands"][0]["volume"], "the host's");
    assert!(json["demands"][0].get("arrivals").is_none());
}
