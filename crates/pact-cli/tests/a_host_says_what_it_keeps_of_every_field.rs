//! `pact check --target <table.yaml>`: every field a tree writes, against what
//! a host keeps of it.
//!
//! A host that imports PACT into its own records keeps some fields as written,
//! builds others out of its own parts and has nothing for the rest, and it
//! knows which is which. What it cannot know is which fields one tree WROTE,
//! and on the day PACT gains a field its table never heard of, a tree writing
//! it loses it with nothing said. So the host hands over its table and gets
//! back, per agent, every written field carried, mapped or lost, with where it
//! is — and, on their own, the written fields the table does not mention.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn desk() -> String {
    repo()
        .join("examples/refund-desk")
        .to_string_lossy()
        .into_owned()
}

/// The table a host that imports agents into its own records would hand over.
fn registry() -> String {
    repo()
        .join("tests/targets/an-agent-registry.yaml")
        .to_string_lossy()
        .into_owned()
}

fn checked(args: &[&str]) -> (i32, Value) {
    let out = pact().args(args).output().expect("runs");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let parsed = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}:\n{text}"));
    (out.status.code().unwrap_or(-1), parsed)
}

fn table_in(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("pact-target-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.yaml");
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

/// Every entry the report lists, in any bucket, as `(path, bucket)`.
fn entries(target: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut take = |who: &str, b: &Value| {
        for bucket in ["carried", "mapped", "lost"] {
            for e in b[bucket].as_array().unwrap() {
                out.push((
                    who.to_string(),
                    bucket.to_string(),
                    e["path"].as_str().unwrap().to_string(),
                ));
            }
        }
    };
    for (key, b) in target["agents"].as_object().unwrap() {
        take(key, b);
    }
    take("", &target["workspace"]);
    out
}

/// A table that keeps every field the specification has, so the walk goes
/// everywhere and lists every field written.
fn everything_kept() -> String {
    let spec = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut rows = String::from("fields:\n");
    let mut group = String::new();
    let mut in_fields = false;
    for line in spec.lines() {
        let indent = line.len() - line.trim_start().len();
        let word = line.trim().trim_end_matches(':');
        if indent == 2 && line.trim_end().ends_with(':') && !line.trim().starts_with('#') {
            group = word.to_string();
            in_fields = false;
        } else if indent == 4 && line.trim() == "fields:" {
            in_fields = true;
        } else if indent == 4 {
            in_fields = false;
        } else if in_fields
            && indent == 6
            && line.trim_end().ends_with(':')
            && !line.trim().starts_with('#')
        {
            rows.push_str(&format!(
                "  {group}.{word}: {{outcome: mapped, how: kept}}\n"
            ));
        }
    }
    table_in("everything", &rows)
}

#[test]
fn with_the_hosts_table_every_written_field_is_carried_mapped_or_lost() {
    let (code, report) = checked(&["check", "--json", "--target", &registry(), &desk()]);
    assert_eq!(code, 0, "{report}");
    let target = &report["target"];
    assert_eq!(
        target["silent_losses"],
        Value::Array(vec![]),
        "the table has a row for every field refund-desk writes"
    );
    let agents: BTreeSet<&str> = target["agents"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        agents,
        BTreeSet::from(["fraud-checker", "policy-checker", "refund-desk"])
    );
    let listed = entries(target);
    let has = |who: &str, bucket: &str, path: &str| {
        listed
            .iter()
            .any(|(w, b, p)| w == who && b == bucket && p == path)
    };
    assert!(has(
        "refund-desk",
        "mapped",
        "agents.refund-desk.instructions"
    ));
    assert!(has("refund-desk", "lost", "agents.refund-desk.limits"));
    assert!(
        !listed
            .iter()
            .any(|(_, _, p)| p.starts_with("agents.refund-desk.limits.")),
        "a lost field is lost whole: what is inside it is not listed again"
    );
    assert!(
        has("fraud-checker", "mapped", "policies.approvals.ask-a-person"),
        "a policy that applies to every agent is each agent's"
    );
    assert!(
        has("refund-desk", "mapped", "ports.slack.through"),
        "a port is the agent's it answers"
    );
    assert!(
        has(
            "refund-desk",
            "lost",
            "tools.payments.actions.issue-refund.spends-money"
        ),
        "a tool is the agent's that uses it, all the way down"
    );
    assert!(
        !has(
            "policy-checker",
            "lost",
            "tools.payments.actions.issue-refund.spends-money"
        ),
        "and only the agents that use it"
    );
    assert!(
        has("", "lost", "evals"),
        "what no agent reaches is the workspace's"
    );
    let lost = target["agents"]["refund-desk"]["lost"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == "agents.refund-desk.limits")
        .unwrap();
    assert_eq!(lost["field"], "agent.limits");
    assert_eq!(lost["file"], "agents/refund-desk/limits.yaml");
    assert_eq!(lost["how"], "no ceilings");
    assert_eq!(
        lost["row"]["review"], "Can't convert",
        "the host's own keys come back"
    );
}

#[test]
fn every_field_a_tree_writes_is_listed_once_per_agent_that_has_it() {
    let (code, report) = checked(&["check", "--json", "--target", &everything_kept(), &desk()]);
    assert_eq!(code, 0, "{report}");
    let target = &report["target"];
    assert_eq!(target["silent_losses"], Value::Array(vec![]), "{target}");
    let listed = entries(target);
    let mut seen = BTreeSet::new();
    for (who, _, path) in &listed {
        assert!(
            seen.insert((who.clone(), path.clone())),
            "{path} is listed twice for '{who}'"
        );
    }
    for path in [
        "agents.refund-desk.limits.cost-per-request-under",
        "evals.cases.clear-approve.expect",
        "skills.refund-policy.content",
        "resources.payments-server.auth.by-reference",
        "policies.approvals.ask-a-person[0].when[0].more-than",
    ] {
        assert!(
            listed.iter().any(|(_, _, p)| p == path),
            "{path} is written and not listed"
        );
    }
}

#[test]
fn a_written_field_the_table_does_not_mention_is_a_silent_loss_with_its_place() {
    let text = std::fs::read_to_string(registry()).unwrap();
    let without = table_in(
        "without",
        &text.replace("  port.through:", "  # port.through:"),
    );
    let (code, report) = checked(&["check", "--json", "--target", &without, &desk()]);
    assert_eq!(
        code, 0,
        "a silent loss is a finding about the host, not a problem in the tree"
    );
    let silent = report["target"]["silent_losses"].as_array().unwrap();
    let paths: BTreeSet<&str> = silent.iter().map(|s| s["path"].as_str().unwrap()).collect();
    assert_eq!(
        paths,
        BTreeSet::from(["ports.email.through", "ports.slack.through"])
    );
    let slack = silent
        .iter()
        .find(|s| s["path"] == "ports.slack.through")
        .unwrap();
    assert_eq!(slack["field"], "port.through");
    assert_eq!(slack["file"], "ports/slack.yaml");
    assert_eq!(slack["line"], 3);
    assert_eq!(slack["agents"], serde_json::json!(["refund-desk"]));
}

#[test]
fn a_row_that_decides_nothing_is_said_and_a_row_with_no_outcome_is_refused() {
    let table = table_in(
        "bad",
        "fields:\n  agent.instructions: {outcome: kept}\n  agent.nothing-like-this: {outcome: loss}\n  \
         spec.model: {outcome: carried}\n",
    );
    let (code, report) = checked(&["check", "--json", "--target", &table, &desk()]);
    assert_eq!(
        code, 1,
        "a table the report cannot be read against fails the check"
    );
    let rules: Vec<&str> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules
            .iter()
            .filter(|r| **r == "target/not-an-outcome")
            .count(),
        1,
        "{rules:?}"
    );
    assert_eq!(
        rules
            .iter()
            .filter(|r| **r == "target/a-row-for-nothing")
            .count(),
        2,
        "{rules:?}"
    );
}

#[test]
fn a_row_without_how_reads_construct_so_the_registry_shape_is_a_table() {
    let table = table_in(
        "construct",
        "pydantic-ai: \"2.54\"\nfields:\n  workspace.name: {construct: \"Agent(name=...)\", outcome: carried}\n",
    );
    let (_, report) = checked(&["check", "--json", "--target", &table, &desk()]);
    let carried = &report["target"]["workspace"]["carried"][0];
    assert_eq!(carried["path"], "name");
    assert_eq!(carried["how"], "Agent(name=...)");
}

#[test]
fn without_json_the_report_follows_the_check_in_words() {
    let out = pact()
        .args(["check", "--target", &registry(), &desk()])
        .output()
        .expect("runs");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("Against "), "{text}");
    assert!(text.contains("agent 'refund-desk': "), "{text}");
    assert!(
        text.contains("Every field written is in the table."),
        "{text}"
    );
}
