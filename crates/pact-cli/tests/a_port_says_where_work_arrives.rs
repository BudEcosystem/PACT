//! A port says where work arrives in the system that carries it, what sort of
//! system that is, and what the system calls what arrives — so a runtime binds
//! it to one of its own connections from fields, not from `description:`
//! prose. And on a port that answers an agent, what makes two messages one
//! conversation is written in words a runtime can group by.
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

/// A one-agent workspace with one port, written as given.
fn with_port(name: &str, port: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-port-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(dst.join("agents/desk")).unwrap();
    std::fs::create_dir_all(dst.join("ports")).unwrap();
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: Ports\ndescription: A probe.\nallow-egress: []\ntime-zone: Europe/London\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        "description: Answers.\ninstructions: Answer the question.\n",
    )
    .unwrap();
    std::fs::write(dst.join("ports/in.yaml"), port).unwrap();
    dst
}

/// The check as data: exit code, and every diagnostic's rule.
fn checked(dst: &Path) -> (i32, Vec<String>, Value) {
    let out = pact()
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let rules = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["rule"].as_str().unwrap().to_string())
        .collect();
    (out.status.code().unwrap_or(-1), rules, report)
}

#[test]
fn the_worked_examples_ports_carry_the_three_lines_and_check_clean() {
    let out = pact()
        .args([
            "show",
            repo().join("examples/refund-desk").to_str().unwrap(),
        ])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let slack = &doc["ports"]["slack"];
    assert_eq!(slack["reached-in"], "#support");
    assert_eq!(slack["category"], "chat");
    assert_eq!(slack["arrives-as"], serde_json::json!(["message"]));
    assert_eq!(
        slack["same-conversation-when"],
        serde_json::json!(["thread"])
    );
    assert_eq!(doc["ports"]["email"]["category"], "email");
}

#[test]
fn a_category_is_one_of_the_six_and_a_place_needs_its_system() {
    let dst = with_port(
        "category",
        "description: In.\nkind: event\nanswers: desk\ncategory: pager\nreached-in: \"#ops\"\n",
    );
    let (code, rules, report) = checked(&dst);
    assert_eq!(code, 1, "{report}");
    let refused = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["rule"] == "schema/wrong-type")
        .unwrap_or_else(|| panic!("{rules:?}"));
    let said = format!("{}{}", refused["message"], refused["fix"]);
    assert!(said.contains("monitoring"), "the six are named: {said}");
    assert!(
        rules.contains(&"schema/missing-companion".to_string()),
        "`reached-in:` names a place in the `through:` system, so it needs one: {rules:?}"
    );
}

#[test]
fn nothing_arrives_at_a_timer() {
    let dst = with_port(
        "timer",
        "description: Weekly.\nevery: Friday at 4pm\nanswers: desk\nsays: Summarise.\n\
         arrives-as: [tick]\n",
    );
    let (code, rules, _) = checked(&dst);
    assert_eq!(code, 1);
    assert_eq!(rules, vec!["loader/nothing-arrives-at-a-timer".to_string()]);
}

#[test]
fn a_conversation_said_in_words_is_a_warning_with_the_word_to_write() {
    let dst = with_port(
        "words",
        "description: Chat.\nkind: conversation\nthrough: slack\nanswers: desk\n\
         same-conversation-when: [they are in the same thread, same customer]\n",
    );
    let (code, rules, report) = checked(&dst);
    assert_eq!(code, 0, "a warning, not a refusal: {report}");
    assert_eq!(
        rules,
        vec![
            "loader/a-conversation-said-in-words".to_string(),
            "loader/a-conversation-said-in-words".to_string()
        ]
    );
    let fixes: Vec<&str> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["fix"].as_str().unwrap())
        .collect();
    assert_eq!(fixes[0], "Write `thread` instead.");
    assert!(fixes[1].contains("`direct-message`"), "{fixes:?}");

    let dst = with_port(
        "bound",
        "description: Chat.\nkind: conversation\nthrough: slack\nanswers: desk\n\
         reached-in: \"#support\"\ncategory: chat\narrives-as: [message, app_mention]\n\
         same-conversation-when: [thread, sender]\n",
    );
    let (code, rules, _) = checked(&dst);
    assert_eq!((code, rules.len()), (0, 0), "{rules:?}");
}
