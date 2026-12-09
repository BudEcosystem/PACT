//! P24: a port says when a conversation ends (`conversation-ends-after:`),
//! keys one by a field of what arrives (`same-conversation-when:
//! [event.issue.key]`), and, on a port that answers an agent, starts one run
//! only once several things have come (`gathers:`). A timer is sent nothing, so
//! none of the three means anything there.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A workspace with an agent `desk`, a workflow `triage`, and one port,
/// `ports/linear.yaml`, written as `port`.
fn with_port(port: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-gathers-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    for dir in ["agents/desk", "workflows", "ports"] {
        std::fs::create_dir_all(dst.join(dir)).unwrap();
    }
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: g\ndescription: Gathers.\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        "description: Answers.\ninstructions: Answer briefly.\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("workflows/triage.yaml"),
        "description: Says it was seen.\naccepts:\n  issue: text\nanswers-with:\n  verdict: text, \
         optional\nstarts-at: reply\nsteps:\n  reply:\n    does: answer\n",
    )
    .unwrap();
    std::fs::write(dst.join("ports/linear.yaml"), port).unwrap();
    dst
}

/// An event port answering `desk`, with `more` after its own lines.
fn agents_port(more: &str) -> String {
    format!(
        "description: Issues from Linear.\nkind: event\nthrough: linear\nanswers: desk\n\
         arrives-as: [issue.created, comment.created]\n{more}"
    )
}

fn said(port: &str) -> (i32, Vec<(String, String)>) {
    let dst = with_port(port);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dst);
    (
        out.status.code().unwrap_or(-1),
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["severity"] != "note")
            .map(|d| {
                (
                    d["rule"].as_str().unwrap().to_string(),
                    d["severity"].as_str().unwrap().to_string(),
                )
            })
            .collect(),
    )
}

fn rules(port: &str) -> Vec<String> {
    said(port).1.into_iter().map(|(r, _)| r).collect()
}

fn clean(port: &str) {
    let (code, found) = said(port);
    assert_eq!((code, found.len()), (0, 0), "{port}\n{found:?}");
}

const GATHERS: &str = "same-conversation-when: [event.issue.key]\nconversation-ends-after: 2 hours\n\
     gathers:\n  arrivals: [issue.created, comment.created]\n  within: 10 minutes\n  \
     if-some-never-come: start-with-what-came\n";

#[test]
fn a_field_of_what_arrives_keys_a_conversation_on_an_agents_port() {
    clean(&agents_port("same-conversation-when: [event.issue.key]\n"));
    assert_eq!(
        rules(&agents_port(
            "same-conversation-when: [they are about the same issue]\n"
        )),
        vec!["loader/a-conversation-said-in-words"],
        "words are still words"
    );
}

#[test]
fn a_conversation_ends_after_a_quiet_spell_and_needs_a_key_to_end() {
    clean(&agents_port(
        "same-conversation-when: [thread]\nconversation-ends-after: 2 hours\n",
    ));
    assert_eq!(
        rules(&agents_port("conversation-ends-after: 2 hours\n")),
        vec!["schema/missing-companion"]
    );
}

#[test]
fn a_port_that_answers_an_agent_gathers_what_arrives() {
    clean(&agents_port(GATHERS));
    assert_eq!(
        rules(&agents_port(&GATHERS.replace(
            "arrivals: [issue.created, comment.created]",
            "arrivals: [issue.created, comment.edited]"
        ))),
        vec!["loader/gathers-what-never-arrives"]
    );
    assert_eq!(
        rules(&agents_port(&GATHERS.replace("  within: 10 minutes\n", ""))),
        vec!["schema/missing-field"],
        "how long it waits is written, never assumed"
    );
}

#[test]
fn a_gathering_on_a_workflows_port_is_refused() {
    let port = agents_port(GATHERS)
        .replace("answers: desk", "answers: triage")
        .replace("[event.issue.key]", "[issue]");
    assert_eq!(rules(&port), vec!["loader/a-gathering-on-a-workflows-port"]);
    let without: String = port.split("gathers:").next().unwrap().to_string();
    clean(&without);
}

#[test]
fn a_gathering_that_outlasts_its_conversation_is_warned_about() {
    let (code, found) = said(&agents_port(
        &GATHERS.replace("within: 10 minutes", "within: 3 hours"),
    ));
    assert_eq!(code, 0, "{found:?}");
    assert_eq!(
        found,
        vec![(
            "loader/a-gathering-that-outlasts-its-conversation".to_string(),
            "warning".to_string()
        )]
    );
}

#[test]
fn a_repeat_ignored_after_its_conversation_ended_is_warned_about() {
    let skips = "if-still-running: skip\nsame-conversation-when: [thread]\n\
                 conversation-ends-after: 1 hour\n";
    let (code, found) = said(&agents_port(&format!(
        "{skips}counts-as-the-same-for: 2 hours\n"
    )));
    assert_eq!(code, 0, "{found:?}");
    assert_eq!(
        found,
        vec![(
            "loader/a-repeat-ignored-after-its-conversation-ended".to_string(),
            "warning".to_string()
        )]
    );
    clean(&agents_port(&format!(
        "{skips}counts-as-the-same-for: 10 minutes\n"
    )));
}

#[test]
fn nothing_arrives_at_a_timer_to_gather_end_or_read() {
    let timer = "description: Every morning.\nevery: weekday mornings at 9\nin-time-zone: \
                 Europe/London\nanswers: desk\nsays: Summarise yesterday.\n";
    clean(timer);
    for (line, also) in [
        (
            "gathers:\n  arrivals: [issue.created]\n  within: 10 minutes\n  \
             if-some-never-come: start-nothing\nsame-conversation-when: [thread]\n",
            // `gathers:` needs `arrives-as:`, which a timer is already refused.
            vec!["schema/missing-companion"],
        ),
        (
            "same-conversation-when: [thread]\nconversation-ends-after: 1 hour\n",
            vec![],
        ),
        ("same-conversation-when: [event.issue.key]\n", vec![]),
    ] {
        let mut found = rules(&format!("{timer}{line}"));
        found.retain(|r| !also.contains(&r.as_str()));
        assert_eq!(found, vec!["loader/nothing-arrives-at-a-timer"], "{line}");
    }
}
