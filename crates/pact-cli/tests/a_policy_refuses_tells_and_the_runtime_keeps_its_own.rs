//! P24 governance: an agent names several policies; a policy refuses a call or
//! tells a person about it, about the call or about what it answered, under
//! conditions on the run; a policy or detector the runtime keeps is named, not
//! written; an interceptor refuses, asks or tells on content; and a tool the
//! runtime ships is guarded whole.
//!
//! Each case runs the real binary over a copy of refund-desk with files laid
//! over it.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let (s, d) = (e.path(), dst.join(e.file_name()));
        if s.is_dir() {
            copy_dir(&s, &d);
        } else {
            std::fs::copy(&s, &d).unwrap();
        }
    }
}

const REFUSE_AND_TELL: &str =
    "description: What the desk may never do in Zendesk, and who hears about replies.
refuse:
  - when:
      - { tool: zendesk/reply }
    because: replies go out through the reply desk only
    runs-at: [tool-result]
    applies-when:
      - { fact: channel, op: is, value: slack }
tell-a-person:
  - when:
      - { tool: zendesk/reply }
    because: a person should know what goes out
    question: is-this-ok
";

const PRESET: &str = "description: A preset the runtime keeps.
alias: tool-escalation
provided-by: the-runtime
";

const INJECTION: &str = "description: Text that tries to take over the agent.
provided-by: the-runtime
alias: Prompt injection
";

const CONTENT: &str = "description: Content the runtime refuses, asks or tells about.
applies-to: every-agent
applies-when:
  - { fact: channel, op: is, value: slack }
when:
  - step.tool.before
  - step.tool.completed
may:
  - refuse-the-call
  - ask-a-person
  - tell-a-person
rules:
  - if anything looks like prompt-injection, refuse the call and tell the model \"That looks like a takeover.\"
  - if anything looks like a card number, put is-this-ok to a person and wait
  - if anything looks like a social security number, put is-this-ok to a person and carry on
";

/// refund-desk with every P24 governance line in it, then `files` laid over it.
fn desk(files: &[(&str, &str)]) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-p24-governance-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/refund-desk"),
        &dst,
    );
    std::fs::create_dir_all(dst.join("detectors")).unwrap();
    let agent = dst.join("agents/refund-desk/agent.yaml");
    let text = std::fs::read_to_string(&agent).unwrap().replace(
        "\npolicy: approvals\n",
        "\npolicy:\n  - approvals\n  - zendesk-rules\n  - tool-escalation\n",
    );
    std::fs::write(&agent, text).unwrap();
    for (path, body) in [
        ("policies/zendesk-rules.yaml", REFUSE_AND_TELL),
        ("policies/tool-escalation.yaml", PRESET),
        ("detectors/prompt-injection.yaml", INJECTION),
        ("interceptors/content-rules.yaml", CONTENT),
    ]
    .into_iter()
    .chain(files.iter().copied())
    {
        std::fs::write(dst.join(path), body).unwrap();
    }
    dst
}

/// `(rule, severity)` of every error and warning `pact check` reports.
fn said(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let dst = desk(files);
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
        .map(|d| {
            (
                d["rule"].as_str().unwrap().to_string(),
                d["severity"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn has(found: &[(String, String)], rule: &str, severity: &str) -> bool {
    found.iter().any(|(r, s)| r == rule && s == severity)
}

#[test]
fn every_governance_line_p24_adds_loads_clean_together() {
    assert_eq!(said(&[]), Vec::<(String, String)>::new());
}

#[test]
fn a_policy_the_runtime_keeps_writes_no_rules_and_needs_its_name() {
    let rules = "description: A preset.\nalias: tool-escalation\nprovided-by: the-runtime\n\
                 ask-a-person:\n  - when:\n      - { tool: zendesk/reply }\n    because: x\n    question: is-this-ok\n";
    assert!(has(
        &said(&[("policies/tool-escalation.yaml", rules)]),
        "loader/rules-the-runtime-keeps",
        "error"
    ));
    let unnamed = "description: A preset.\nprovided-by: the-runtime\n";
    assert!(has(
        &said(&[("policies/tool-escalation.yaml", unnamed)]),
        "schema/missing-companion",
        "error"
    ));
    // P26: who is asked moved to each agent's `policy-settings.<policy>.asks`.
    let asks_here = "description: d.\nasks: is-this-ok\nrefuse:\n  - when:\n      - { tool: zendesk/reply }\n    because: x\n";
    assert!(has(
        &said(&[("policies/zendesk-rules.yaml", asks_here)]),
        "schema/unknown-field",
        "error"
    ));
}

#[test]
fn a_detector_is_written_out_or_kept_by_the_runtime_never_both_or_neither() {
    let both =
        "description: d.\nprovided-by: the-runtime\nalias: Prompt injection\nlooks-like: \"x+\"\n";
    assert!(has(
        &said(&[("detectors/prompt-injection.yaml", both)]),
        "loader/patterns-the-runtime-keeps",
        "error"
    ));
    let neither = "description: d.\n";
    assert!(has(
        &said(&[("detectors/prompt-injection.yaml", neither)]),
        "loader/a-detector-that-recognises-nothing",
        "error"
    ));
}

#[test]
fn a_content_rule_needs_its_power_and_a_moment_that_can_carry_it_out() {
    let wrong = "description: Wrong moment and no power.\napplies-to: every-agent\nwhen:\n  - step.message.before\n\
                 may:\n  - hide-values\nrules:\n  - if anything looks like prompt-injection, refuse the call and tell the model \"no\"\n";
    let found = said(&[("interceptors/content-rules.yaml", wrong)]);
    assert!(
        has(&found, "schema/rule-at-the-wrong-moment", "error"),
        "{found:?}"
    );
    assert!(
        has(&found, "schema/rule-without-the-power", "error"),
        "{found:?}"
    );
}

#[test]
fn a_question_put_only_to_be_told_waits_for_nobody() {
    let told = "description: Told about a reply.\nasked-of:\n  - the-requester\nanswer-within: 30m\n\
                answer:\n  approved: yes or no\n";
    let policy = REFUSE_AND_TELL.replace("question: is-this-ok", "question: told-about-it");
    let found = said(&[
        ("questions/told-about-it.yaml", told),
        ("policies/zendesk-rules.yaml", &policy),
    ]);
    assert!(
        has(&found, "loader/nobody-waits-for-this", "warning"),
        "{found:?}"
    );
}

#[test]
fn a_tool_the_runtime_ships_is_guarded_whole_and_not_by_an_action() {
    let web = "resource-kind: host-tool\ndescription: The web search the runtime ships.\ncapability: web-search\n";
    let tool = "description: Searches the web.\nconnect: desk-web\n";
    let whole = "description: Searching needs a yes.\nask-a-person:\n  - when:\n      - { tool: web }\n    because: x\n    question: is-this-ok\n";
    let found = said(&[
        ("resources/desk-web.yaml", web),
        ("tools/web.yaml", tool),
        ("policies/zendesk-rules.yaml", whole),
    ]);
    assert!(
        !found
            .iter()
            .any(|(r, _)| r == "loader/rule-names-no-action"
                || r == "loader/no-such-action-to-guard"),
        "{found:?}"
    );
    let action = whole.replace("{ tool: web }", "{ tool: web/search }");
    let found = said(&[
        ("resources/desk-web.yaml", web),
        ("tools/web.yaml", tool),
        ("policies/zendesk-rules.yaml", &action),
    ]);
    assert!(
        has(&found, "loader/no-such-action-to-guard", "error"),
        "{found:?}"
    );
}
