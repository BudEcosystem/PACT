//! P24: how an agent's model is called — `thinking:`'s seven words, and
//! `thinking-at-most:`, `call-times-out-after:` and `logprobs:` under
//! `settings:` — how many times it may try a tool that keeps failing
//! (`tool-tries-at-most:`), how it is served to every caller at once
//! (`serving:`), and what its A2A card says beyond its name (`card:`, which
//! `pact card` publishes).
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One folder per tree: the tests run at once, and two sharing a folder overwrite each other.
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

/// A workspace of one agent, `desk`, with `agent` added to its `agent.yaml`
/// and every other file in `more`.
fn tree(agent: &str, more: &[(&str, &str)]) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-served-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(dst.join("agents/desk")).unwrap();
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: served\ndescription: One agent, served.\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        format!("description: Answers.\ninstructions: Answer briefly.\n{agent}"),
    )
    .unwrap();
    for (path, text) in more {
        let at = dst.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    dst
}

/// `(rule, severity, message, fix)` for everything but notes, and the exit code.
fn said(dst: &Path) -> (i32, Vec<(String, String, String, String)>) {
    let out = pact()
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let found = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] != "note")
        .map(|d| {
            (
                d["rule"].as_str().unwrap().to_string(),
                d["severity"].as_str().unwrap().to_string(),
                d["message"].as_str().unwrap().to_string(),
                d["fix"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let _ = std::fs::remove_dir_all(dst);
    (out.status.code().unwrap_or(-1), found)
}

fn rules(agent: &str) -> Vec<(String, String)> {
    said(&tree(agent, &[]))
        .1
        .into_iter()
        .map(|(rule, severity, ..)| (rule, severity))
        .collect()
}

fn clean(agent: &str) {
    let (code, found) = said(&tree(agent, &[]));
    assert_eq!((code, found.len()), (0, 0), "{agent}\n{found:?}");
}

#[test]
fn every_word_for_how_hard_it_thinks_loads() {
    for word in [
        "none",
        "minimal",
        "low",
        "medium",
        "high",
        "very-high",
        "the-model-picks",
    ] {
        clean(&format!("settings:\n  thinking: {word}\n"));
    }
    assert_eq!(
        rules("settings:\n  thinking: maximum\n"),
        vec![("schema/wrong-type".to_string(), "error".to_string())]
    );
}

#[test]
fn a_thinking_budget_beside_no_thinking_is_refused() {
    assert_eq!(
        rules("settings:\n  thinking: none\n  thinking-at-most: 8k\n"),
        vec![(
            "loader/a-thinking-budget-with-no-thinking".to_string(),
            "error".to_string()
        )]
    );
    clean("settings:\n  thinking: low\n  thinking-at-most: 8k\n");
    let alone = rules("settings:\n  thinking-at-most: 8k\n");
    assert_eq!(
        alone,
        vec![("schema/missing-companion".to_string(), "error".to_string())],
        "with no `thinking:` at all, `needs-also:` says so, once"
    );
}

#[test]
fn thinking_that_leaves_no_room_to_answer_is_warned_about() {
    let (code, found) = said(&tree(
        "settings:\n  thinking: high\n  thinking-at-most: 8k\n  max-tokens: 4000\n",
        &[],
    ));
    assert_eq!(code, 0, "a warning, not a refusal: {found:?}");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "loader/thinking-that-leaves-no-room-to-answer");
    assert_eq!(found[0].1, "warning");
    assert!(
        found[0].2.contains("8000") && found[0].2.contains("4000"),
        "{found:?}"
    );
    clean("settings:\n  thinking: high\n  thinking-at-most: 8k\n  max-tokens: 16000\n");
}

#[test]
fn a_call_allowed_longer_than_its_run_is_warned_about() {
    for limit in ["runs-for-at-most: 2 minutes", "finishes-within: 2 minutes"] {
        let limits = format!("limits:\n  {limit}\n  when-it-runs-out: stop-and-say-so\n");
        let (_, found) = said(&tree(
            &format!("settings:\n  call-times-out-after: 5 minutes\n{limits}"),
            &[],
        ));
        assert_eq!(found.len(), 1, "{limit}: {found:?}");
        assert_eq!(found[0].0, "loader/a-call-allowed-longer-than-its-run");
        assert_eq!(found[0].1, "warning");
        let line = limit.split(':').next().unwrap();
        assert!(
            found[0].2.contains(line),
            "names the line it is held to: {found:?}"
        );
        clean(&format!("settings:\n  call-times-out-after: 60s\n{limits}"));
    }
    clean("settings:\n  call-times-out-after: 60s\n  logprobs: yes\n");
}

#[test]
fn a_new_setting_a_model_ignores_is_refused_like_any_other() {
    let catalogue = "models:\n  \
         local-desk:\n    \
         family: local-desk\n    \
         served-by:\n      \
         - { runtime: ollama, endpoint: local }\n    \
         capabilities:\n      \
         ignores: [logprobs]\n      \
         ignores-while-thinking: [thinking-at-most]\n";
    let (_, found) = said(&tree(
        "model: local-desk\nsettings:\n  logprobs: yes\n",
        &[("models/catalog.yaml", catalogue)],
    ));
    assert!(
        found
            .iter()
            .any(|f| f.0 == "loader/a-setting-the-model-ignores"),
        "{found:?}"
    );
    let (_, found) = said(&tree(
        "model: local-desk\nsettings:\n  thinking: low\n  thinking-at-most: 2k\n",
        &[("models/catalog.yaml", catalogue)],
    ));
    assert!(
        found
            .iter()
            .any(|f| f.0 == "loader/a-setting-ignored-while-it-thinks"),
        "{found:?}"
    );
    let (code, found) = said(&tree(
        "model: local-desk\nsettings:\n  call-times-out-after: 30s\n",
        &[("models/catalog.yaml", catalogue)],
    ));
    assert_eq!((code, found.len()), (0, 0), "{found:?}");
}

#[test]
fn a_tool_that_keeps_failing_is_tried_as_often_as_written() {
    let dst = tree("tool-tries-at-most: 3\n", &[]);
    let out = pact()
        .args(["show", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["agents"]["desk"]["tool-tries-at-most"], 3);
    let _ = std::fs::remove_dir_all(&dst);
    clean("tool-tries-at-most: 1\n");
    assert_eq!(
        rules("tool-tries-at-most: 0\n")
            .into_iter()
            .map(|(r, _)| r)
            .collect::<Vec<_>>(),
        vec!["schema/below-the-floor".to_string()]
    );
}

#[test]
fn ready_for_more_than_it_may_run_is_refused() {
    assert_eq!(
        rules("serving:\n  runs-at-once-at-most: 4\n  kept-ready-for: 6\n"),
        vec![(
            "loader/ready-for-more-than-it-may-run".to_string(),
            "error".to_string()
        )]
    );
    clean(
        "serving:\n  runs-at-once-at-most: 4\n  kept-ready-for: 2\n  runs-per-minute-at-most: 60\n",
    );
}

#[test]
fn room_to_grow_that_is_not_there_is_warned_about() {
    let growing = |lines: &str| rules(&format!("serving:\n  grows-with-demand: yes\n{lines}"));
    let warned = vec![(
        "loader/room-to-grow-that-is-not-there".to_string(),
        "warning".to_string(),
    )];
    assert_eq!(growing(""), warned, "nothing to grow to");
    assert_eq!(
        growing("  runs-at-once-at-most: 4\n  kept-ready-for: 4\n"),
        warned,
        "already at the top"
    );
    clean("serving:\n  grows-with-demand: yes\n  runs-at-once-at-most: 4\n  kept-ready-for: 1\n");
    clean("serving:\n  grows-with-demand: no\n");
}

#[test]
fn a_streamed_answer_read_before_it_is_checked_is_warned_about() {
    for held in [
        "answers-with:\n  reply: text\n",
        "checked-by:\n  - must-not-contain: [guarantee]\n",
    ] {
        assert_eq!(
            rules(&format!("serving:\n  streams-the-answer: yes\n{held}")),
            vec![(
                "loader/a-streamed-answer-read-before-it-is-checked".to_string(),
                "warning".to_string()
            )],
            "{held}"
        );
        clean(&format!("serving:\n  streams-the-answer: no\n{held}"));
    }
    clean("serving:\n  streams-the-answer: yes\n");
}

#[test]
fn how_many_runs_go_at_once_is_said_in_serving_not_in_limits() {
    let (_, found) = said(&tree("limits:\n  at-once-at-most: 4\n", &[]));
    let refusal = found
        .iter()
        .find(|f| f.0 == "loader/a-line-this-stage-never-reads")
        .unwrap_or_else(|| panic!("{found:?}"));
    assert!(
        refusal.3.contains("serving:") && refusal.3.contains("runs-at-once-at-most"),
        "the fix points at the line that says it: {}",
        refusal.3
    );
}

fn card(dst: &Path) -> Value {
    let out = pact()
        .args(["card", "desk", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_written_card_is_published_in_the_a2a_shape() {
    let written = "uses: [notes]\n\
         card:\n  \
         skills:\n    \
         triage:\n      \
         name: Triage a ticket\n      \
         description: Says how urgent a ticket is and who should take it.\n      \
         tags: [support, triage]\n      \
         examples: [How urgent is ticket 4411?]\n      \
         takes: [text/plain]\n      \
         gives: [application/json]\n  \
         made-by:\n    \
         organisation: Example Support\n    \
         website: https://support.example.com\n  \
         documentation: https://support.example.com/desk\n  \
         icon: https://support.example.com/desk.png\n";
    let dst = tree(
        written,
        &[(
            "skills/notes/SKILL.md",
            "---\nname: notes\ndescription: How we answer.\n---\nAnswer briefly.\n",
        )],
    );
    let published = card(&dst);
    let skills = published["skills"].as_array().unwrap();
    assert_eq!(
        skills.len(),
        1,
        "written skills replace the derived ones: {skills:?}"
    );
    assert_eq!(skills[0]["id"], "triage");
    assert_eq!(skills[0]["name"], "Triage a ticket");
    assert_eq!(skills[0]["tags"], serde_json::json!(["support", "triage"]));
    assert_eq!(skills[0]["inputModes"], serde_json::json!(["text/plain"]));
    assert_eq!(
        skills[0]["outputModes"],
        serde_json::json!(["application/json"])
    );
    assert_eq!(
        published["provider"],
        serde_json::json!({"organization": "Example Support", "url": "https://support.example.com"})
    );
    assert_eq!(
        published["documentationUrl"],
        "https://support.example.com/desk"
    );
    assert_eq!(published["iconUrl"], "https://support.example.com/desk.png");
    let _ = std::fs::remove_dir_all(&dst);
}

#[test]
fn a_card_with_no_skills_written_lists_what_it_uses() {
    let dst = tree(
        "uses: [notes]\ncard:\n  documentation: https://support.example.com/desk\n",
        &[(
            "skills/notes/SKILL.md",
            "---\nname: notes\ndescription: How we answer.\n---\nAnswer briefly.\n",
        )],
    );
    let published = card(&dst);
    assert_eq!(published["skills"][0]["id"], "notes");
    assert!(published.get("provider").is_none(), "{published}");
    let _ = std::fs::remove_dir_all(&dst);
}

#[test]
fn an_address_on_a_card_is_never_something_the_box_reaches() {
    let dst = tree(
        "card:\n  made-by:\n    organisation: Example\n    website: https://example.com\n  \
         documentation: https://example.com/desk\n  icon: https://example.com/icon.png\n",
        &[(
            "workspace.yaml",
            "name: served\ndescription: One agent, served.\nallow-egress: []\n",
        )],
    );
    let (code, found) = said(&dst);
    assert_eq!((code, found.len()), (0, 0), "{found:?}");
    let (_, found) = said(&tree(
        "card:\n  skills:\n    triage:\n      name: Triage\n",
        &[],
    ));
    assert_eq!(
        found[0].0, "schema/missing-field",
        "a skill says what it does: {found:?}"
    );
}
