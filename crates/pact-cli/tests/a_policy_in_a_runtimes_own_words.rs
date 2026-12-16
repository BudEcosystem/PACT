//! P26: a policy written in a runtime's own words — rules with a name, the
//! runtime's tool `patterns:`, the things a rule `detects:`, the moments it
//! `runs-at:`, a priority and an on/off line, on five lists including `allow:`
//! and `hide-values:` — and who is asked named once per agent by
//! `policy-settings.<policy>.asks`. Every pairing the schema cannot hold is
//! held by `budrules.rs`.
//!
//! Each case runs the real binary over a small workspace on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

const FILES: &[(&str, &str)] = &[
    (
        "workspace.yaml",
        r#"name: p26a
description: P26 smoke test.
workspace-id: p26a-0001
pact-version: pact.dev/v1
allow-egress: [llm]
"#,
    ),
    (
        "agents/gv-ask.yaml",
        r#"name: gv-ask
description: Asks before each web search.
model:
  - { id: claude-sonnet-5-5, alias: claude-sonnet-5-5 }
instructions: |
  You answer questions. Keep it short.
accepts:
  message: text
policy: [gv-ask]
policy-settings:
  gv-ask:
    mode: enforce
    callers: [end-users, agents, events]
    when:
      - { fact: channel, op: is, value: slack, presence: optional }
    asks: gv-requester-ok
"#,
    ),
    (
        "policies/gv-ask.yaml",
        r#"alias: gv-ask
description: Every web search waits for the requester's yes.
when-rules-conflict: deny-wins
ask-a-person:
  - name: ask-web-search
    patterns: [web_search]
    runs-at: [tool-call]
    applies-when:
      - { fact: channel, op: is, value: slack }
    because: A search leaves the building, so the requester says yes first.
    priority: 10
    enabled: yes
  - name: escalate-jailbreak
    detects: [jailbreak]
    runs-at: [run-start, model-output, run-end]
    because: A takeover attempt needs a person to look.
refuse:
  - name: block-github-writes
    patterns: [github__create*, github__delete*]
    runs-at: [tool-call]
    because: Writes to GitHub go through a person.
tell-a-person:
  - name: tell-search-results
    patterns: [web_search]
    runs-at: [tool-result]
allow:
  - name: allow-github-reads
    patterns: [github__get*]
    priority: 20
hide-values:
  - name: redact-pii
    detects: [pii, card number]
    runs-at: [model-input, model-output]
"#,
    ),
    (
        "detectors/pii.yaml",
        r#"description: Bud's PII probe.
provided-by: the-runtime
alias: Personal Identifiable Information
scanner: pii
level: probe
"#,
    ),
    (
        "detectors/jailbreak.yaml",
        r#"description: Bud's jailbreak probe.
provided-by: the-runtime
alias: Jailbreak Detection
scanner: jailbreak
level: probe
"#,
    ),
    (
        "questions/gv-requester-ok.yaml",
        r#"description: Approval before a web search.
says: May the agent go ahead?
answer: { approved: yes or no }
asked-of: [the-requester, lead@acme.com]
answered-by: enough-of-them
enough-is: 2
remember-approval: no
"#,
    ),
];

const CATALOG: &str = "version: 1\nmodels:\n  claude-sonnet-5-5:\n    family: claude-sonnet-5-5\n    served-by:\n    - runtime: anthropic-api\n";

/// The workspace, with `edits` (file, written, replacement) applied.
fn workspace(edits: &[(&str, &str, &str)]) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-p26-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    for (path, body) in FILES {
        let mut text = body.to_string();
        for (file, written, instead) in edits {
            if file == path {
                assert!(text.contains(written), "{path} has no '{written}'");
                text = text.replacen(written, instead, 1);
            }
        }
        let at = dst.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    std::fs::create_dir_all(dst.join("models")).unwrap();
    std::fs::write(dst.join("models/catalog.yaml"), CATALOG).unwrap();
    dst
}

/// Every error and warning rule `pact check` reports.
fn said(edits: &[(&str, &str, &str)]) -> Vec<String> {
    let dst = workspace(edits);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dst);
    report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] != "note")
        .map(|d| d["rule"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_policy_in_a_runtimes_words_loads_clean() {
    assert_eq!(said(&[]), Vec::<String>::new());
}

#[test]
fn each_rule_names_something_to_check_and_a_moment_it_has() {
    let p = "policies/gv-ask.yaml";
    for (written, instead, rule) in [
        (
            "  - name: escalate-jailbreak\n    detects: [jailbreak]\n",
            "  - name: escalate-jailbreak\n",
            "loader/a-rule-that-checks-nothing",
        ),
        (
            "    patterns: [web_search]\n    runs-at: [tool-call]\n",
            "    patterns: [web_search]\n    runs-at: [model-output]\n",
            "loader/patterns-outside-a-call",
        ),
        (
            "    detects: [jailbreak]\n    runs-at: [run-start, model-output, run-end]\n",
            "    detects: [jailbreak]\n",
            "loader/detects-with-no-moment",
        ),
        (
            "    priority: 10\n",
            "    priority: 10\n    question: gv-requester-ok\n",
            "loader/a-question-on-a-runtime-rule",
        ),
        (
            "  - name: escalate-jailbreak",
            "  - name: ask-web-search",
            "loader/two-rules-one-name",
        ),
        (
            "detects: [pii, card number]",
            "detects: [pii, passport]",
            "loader/not-a-detector",
        ),
        (
            "when-rules-conflict: deny-wins",
            "when-rules-conflict: first-match",
            "schema/wrong-type",
        ),
        (
            "    priority: 10\n",
            "    priority: 10\n    about: what-it-answered\n",
            "schema/unknown-field",
        ),
        (
            "alias: gv-ask\n",
            "alias: gv-ask\nprovided-by: the-runtime\n",
            "loader/rules-the-runtime-keeps",
        ),
    ] {
        let found = said(&[(p, written, instead)]);
        assert!(found.iter().any(|r| r == rule), "{rule}: {found:?}");
    }
}

#[test]
fn a_master_shaped_rule_keeps_its_three_lines() {
    let found = said(&[(
        "policies/gv-ask.yaml",
        "tell-a-person:\n  - name: tell-search-results\n    patterns: [web_search]\n    runs-at: [tool-result]\n",
        "tell-a-person:\n  - because: x\n    when: [{ value: run-inputs.x, is: y }]\n",
    )]);
    assert!(
        found.iter().any(|r| r == "schema/missing-field"),
        "{found:?}"
    );
}

#[test]
fn the_caller_by_voice_answers_alone_and_only_on_a_voice_call() {
    let q = "questions/gv-requester-ok.yaml";
    let found = said(&[(
        q,
        "asked-of: [the-requester, lead@acme.com]",
        "asked-of: [the-caller-by-voice, lead@acme.com]",
    )]);
    assert!(
        found.iter().any(|r| r == "loader/the-caller-with-company"),
        "{found:?}"
    );
    let found = said(&[(
        q,
        "asked-of: [the-requester, lead@acme.com]\nanswered-by: enough-of-them\nenough-is: 2",
        "asked-of: [the-caller-by-voice]",
    )]);
    assert_eq!(
        found,
        vec!["loader/a-caller-with-no-voice".to_string()],
        "{found:?}"
    );
}

#[test]
fn a_question_only_an_agents_settings_name_leaves_silence_to_the_runtime() {
    // Named by a master-shaped rule as well, the question is the agent's own
    // wait again and says what silence does.
    let dst = workspace(&[(
        "policies/gv-ask.yaml",
        "  - name: escalate-jailbreak\n    detects: [jailbreak]\n    runs-at: [run-start, model-output, run-end]\n    because: A takeover attempt needs a person to look.\n",
        "  - because: x\n    when: [{ value: run-inputs.x, is: y }]\n    question: gv-requester-ok\n",
    )]);
    let out = Command::new(env!("CARGO_BIN_EXE_pact"))
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dst);
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["rule"] == "schema/missing-field"
                && d["message"].as_str().unwrap().contains("if-nobody-answers")),
        "{report}"
    );
}
