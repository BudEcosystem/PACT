//! `--json`: a host reads what `pact check` found as data, never as sentences.
//!
//! A product standing between an author and PACT shows the problems in its own
//! screens, blocks on an error and marks the agent each one is about. It could
//! only do that by parsing the rendered text, and that text is reworded
//! whenever a sentence reads badly — which is how the sentences come to read
//! well. So `check` prints one object with the stable rule id as a field of its
//! own, and `show`, `waits` and `discover` put the same object on stderr while
//! their stdout stays exactly what it was. Exit codes do not move.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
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

/// Exit code, stdout, stderr.
fn run(args: &[&str]) -> (i32, String, String) {
    let out = pact().args(args).output().expect("runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("not one JSON object ({e}):\n{text}"))
}

/// The shipped example, copied, with two mistakes: one in an agent's own file
/// and one in a port, which belongs to no one agent.
fn broken(name: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-json-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    copy(&repo().join("examples/refund-desk"), &dst);
    let agent = dst.join("agents/fraud-checker/agent.yaml");
    let text = std::fs::read_to_string(&agent).unwrap();
    std::fs::write(&agent, text.replacen("description:", "descriptoin:", 1)).unwrap();
    let port = dst.join("ports/slack.yaml");
    let text = std::fs::read_to_string(&port).unwrap();
    std::fs::write(
        &port,
        text.replacen("who-can-reach-it:", "who-can-reach:", 1),
    )
    .unwrap();
    dst
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let q = to.join(e.file_name());
        if p.is_dir() {
            copy(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

#[test]
fn check_prints_one_object_with_every_part_of_every_diagnostic() {
    let tree = repo().join("examples/refund-desk");
    let (code, out, _) = run(&["check", "--json", tree.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}");
    let report = parsed(&out);
    for key in [
        "diagnostics",
        "errors",
        "warnings",
        "notes",
        "egress",
        "root",
    ] {
        assert!(report.get(key).is_some(), "no `{key}`:\n{out}");
    }
    assert_eq!(report["errors"], 0);
    assert!(report["notes"].as_u64().unwrap() >= 1, "{out}");
    assert_eq!(
        report["egress"],
        serde_json::json!({ "boundary": "closed", "allows": [] }),
        "the boundary `pact check` states in words, as data"
    );
    assert_eq!(report["root"], tree.to_str().unwrap());
    let first = &report["diagnostics"][0];
    for key in [
        "severity", "rule", "message", "fix", "file", "line", "column", "related", "agent",
    ] {
        assert!(
            first.get(key).is_some(),
            "a diagnostic with no `{key}`: {first}"
        );
    }
    assert!(
        !out.contains("OK —"),
        "the object replaces the report:\n{out}"
    );
}

#[test]
fn each_diagnostic_names_the_agent_it_is_about_and_a_port_names_none() {
    let tree = broken("agents");
    let (code, out, _) = run(&["check", "--json", tree.to_str().unwrap()]);
    assert_eq!(code, 1, "a tree with problems still exits 1:\n{out}");
    let report = parsed(&out);
    assert_eq!(report["errors"], 2, "{out}");
    assert_eq!(
        report["egress"],
        Value::Null,
        "no boundary is stated for a tree that does not load"
    );
    let errors: Vec<&Value> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] == "error")
        .collect();
    let in_agent = errors
        .iter()
        .find(|d| d["file"] == "agents/fraud-checker/agent.yaml")
        .unwrap_or_else(|| panic!("{out}"));
    assert_eq!(in_agent["agent"], "fraud-checker");
    assert_eq!(in_agent["rule"], "schema/unknown-field");
    assert_eq!(in_agent["line"], 2);
    let in_port = errors
        .iter()
        .find(|d| d["file"] == "ports/slack.yaml")
        .unwrap_or_else(|| panic!("{out}"));
    assert_eq!(
        in_port["agent"],
        Value::Null,
        "a port belongs to no one agent"
    );
}

#[test]
fn an_agent_checked_on_its_own_is_reported_relative_to_its_workspace() {
    let tree = broken("in-context");
    let agent = tree.join("agents/fraud-checker");
    let (code, out, _) = run(&["check", "--json", agent.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}");
    let report = parsed(&out);
    assert_eq!(
        report["root"],
        tree.canonicalize().unwrap().to_str().unwrap()
    );
    let rules: Vec<&str> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["rule"].as_str().unwrap())
        .collect();
    assert!(rules.contains(&"schema/unknown-field"), "{out}");
    assert!(
        rules.contains(&"loader/the-workspace-around-it-is-broken"),
        "the problem elsewhere is still said, as a warning:\n{out}"
    );
}

#[test]
fn show_waits_and_discover_keep_stdout_and_put_the_object_on_stderr() {
    let tree = repo().join("examples/refund-desk");
    let path = tree.to_str().unwrap();
    for verb in ["show", "waits", "discover"] {
        let (code, plain, _) = run(&[verb, path]);
        let (json_code, out, err) = run(&[verb, "--json", path]);
        assert_eq!((code, json_code), (0, 0), "{verb}: {err}");
        assert_eq!(plain, out, "`{verb} --json` changed what stdout carries");
        let report = parsed(&err);
        assert_eq!(report["errors"], 0, "{verb}: {err}");
        assert_eq!(report["egress"], Value::Null, "{verb}");
        assert!(report["diagnostics"].is_array(), "{verb}: {err}");
    }
}

#[test]
fn show_refuses_a_broken_tree_with_the_object_and_exit_one() {
    let tree = broken("show");
    let (code, out, err) = run(&["show", "--json", tree.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        out.is_empty(),
        "nothing reaches stdout looking like a document:\n{out}"
    );
    assert_eq!(parsed(&err)["errors"], 2, "{err}");
}

#[test]
fn discover_names_what_it_skipped_and_why() {
    let tree = broken("discover");
    let (code, _, err) = run(&["discover", "--json", tree.to_str().unwrap()]);
    assert_eq!(code, 0);
    let report = parsed(&err);
    assert_eq!(report["skipped"][0]["because"], "2 problem(s)", "{err}");
    assert_eq!(
        report["errors"], 2,
        "the skipped workspace's problems are carried, not only counted"
    );
}

#[test]
fn a_command_that_read_nothing_is_still_one_object_with_exit_two() {
    let (code, _, err) = run(&["check", "--json", "/no/such/folder/anywhere"]);
    assert_eq!(code, 2);
    let report = parsed(&err);
    assert_eq!(report["diagnostics"][0]["rule"], "cli/nothing-was-read");
    let (code, _, err) = run(&["check", "--json", "--quite", "."]);
    assert_eq!(code, 2);
    assert_eq!(parsed(&err)["diagnostics"][0]["rule"], "cli/unknown-option");
}
