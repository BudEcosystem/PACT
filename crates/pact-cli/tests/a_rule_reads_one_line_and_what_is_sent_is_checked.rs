//! P24: a rule may read one line of what it holds (`about:`), and an agent may
//! hold what it is sent to rules before any work starts
//! (`checks-what-it-is-sent:`). `about:` names a line the agent really has —
//! of `answers-with:` on `checked-by:`, of `accepts:` or `run-inputs:` on
//! `checks-what-it-is-sent:` — and means nothing where no lines are named.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

const AGENT: &str = "description: Answers.\ninstructions: Answer briefly.\nevals: evals\n\
    accepts:\n  email: text\n  address: address\nrun-inputs:\n  customer-id: text\n\
    answers-with:\n  decision: one of approved, declined\n  address: address\n";

const SUITE: &str = "description: Checks it.\npopulation: authored-enumeration\nmust-pass: 70%\n";

/// A workspace whose agent `desk` writes `AGENT` and then `agent`, whose suite
/// writes `SUITE` and then `suite`, and whose workflow `triage` writes `stage`
/// under its one stage.
fn tree(agent: &str, suite: &str, stage: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!(
        "pact-about-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dst);
    for dir in ["agents/desk", "evals", "workflows"] {
        std::fs::create_dir_all(dst.join(dir)).unwrap();
    }
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: rules\ndescription: Rules about lines.\nshapes:\n  address:\n    street: text\n    \
         postcode: text\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        format!("{AGENT}{agent}"),
    )
    .unwrap();
    std::fs::write(dst.join("evals/suite.yaml"), format!("{SUITE}{suite}")).unwrap();
    std::fs::write(
        dst.join("workflows/triage.yaml"),
        format!(
            "description: Says it was seen.\naccepts:\n  issue: text\nanswers-with:\n  verdict: \
             text, optional\nstarts-at: reply\nsteps:\n  reply:\n    does: answer\n{stage}"
        ),
    )
    .unwrap();
    dst
}

fn said(agent: &str, suite: &str, stage: &str) -> (i32, Vec<(String, String)>) {
    let dst = tree(agent, suite, stage);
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
                    d["message"].as_str().unwrap().to_string(),
                )
            })
            .collect(),
    )
}

fn rules(agent: &str) -> Vec<String> {
    said(agent, "", "").1.into_iter().map(|(r, _)| r).collect()
}

fn clean(agent: &str, suite: &str, stage: &str) {
    let (code, found) = said(agent, suite, stage);
    assert_eq!(
        (code, found.len()),
        (0, 0),
        "{agent}{suite}{stage}\n{found:?}"
    );
}

#[test]
fn a_rule_about_a_line_of_the_answer_reads_that_line() {
    clean(
        "checked-by:\n  - must-say-one-of: [approved, declined]\n    about: decision\n  \
         - must-not-contain: [PO Box]\n    about: address.street\n",
        "",
        "",
    );
    assert_eq!(
        rules("checked-by:\n  - must-say-one-of: [approved]\n    about: verdict\n"),
        vec!["loader/a-rule-about-a-line-it-does-not-have"]
    );
    let (_, found) = said(
        "checked-by:\n  - must-contain: [\"1\"]\n    about: address.postcod\n",
        "",
        "",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "loader/a-rule-about-a-line-it-does-not-have");
    assert!(found[0].1.contains("address.postcod"), "{found:?}");
}

#[test]
fn what_an_agent_is_sent_is_held_to_rules_about_its_lines() {
    clean(
        "checks-what-it-is-sent:\n  - must-contain: [\"@\"]\n    about: email\n    because: an \
         address has an at sign\n  - must-not-contain: [test]\n    about: customer-id\n  - \
         must-contain: [\"1\"]\n    about: address.postcode\n  - judged: it is a real request\n",
        "",
        "",
    );
    assert_eq!(
        rules("checks-what-it-is-sent:\n  - must-contain: [\"+\"]\n    about: phone\n"),
        vec!["loader/a-rule-about-a-line-it-does-not-have"]
    );
}

#[test]
fn an_agent_that_writes_no_accepts_is_sent_a_message() {
    let dst = std::env::temp_dir().join(format!("pact-about-message-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(dst.join("agents/desk")).unwrap();
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: m\ndescription: A message.\n",
    )
    .unwrap();
    let write = |rule: &str| {
        std::fs::write(
            dst.join("agents/desk/agent.yaml"),
            format!(
                "description: Answers.\ninstructions: Answer briefly.\n\
                 checks-what-it-is-sent:\n  - must-not-contain: [password]\n    about: {rule}\n"
            ),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_pact"))
            .args(["check", dst.to_str().unwrap()])
            .output()
            .expect("runs");
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    assert!(write("message").contains("loaded cleanly"));
    assert!(write("subject").contains("rule: loader/a-rule-about-a-line-it-does-not-have"));
    let _ = std::fs::remove_dir_all(&dst);
}

#[test]
fn an_input_rule_about_what_has_not_happened_is_refused() {
    for shape in [
        "must-call-before: { call: payments/issue-refund, first: payments/look-up-order }",
        "library: numbers-come-from-the-source",
    ] {
        let found = rules(&format!("checks-what-it-is-sent:\n  - {shape}\n"));
        assert!(
            found
                .iter()
                .any(|r| r == "loader/an-input-rule-about-what-has-not-happened"),
            "{shape}: {found:?}"
        );
    }
    clean(
        "checked-by:\n  - library: numbers-come-from-the-source\n",
        "",
        "",
    );
}

#[test]
fn about_a_line_nothing_names_is_refused() {
    let about = "    about: decision\n";
    for (suite, stage) in [
        (
            format!("rules:\n  - must-contain: [ok]\n{about}"),
            String::new(),
        ),
        (
            format!(
                "cases:\n  one:\n    when: hi\n    expect: ok\n    must-also:\n      - \
                 must-contain: [ok]\n    {about}"
            ),
            String::new(),
        ),
        (
            String::new(),
            format!("    checked-by:\n      - must-contain: [seen]\n    {about}"),
        ),
    ] {
        let (_, found) = said("", &suite, &stage);
        let found: Vec<&str> = found.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(
            found,
            vec!["loader/about-a-line-nothing-names"],
            "{suite}{stage}"
        );
    }
    clean(
        "",
        "rules:\n  - must-contain: [ok]\ncases:\n  one:\n    when: hi\n    expect: ok\n",
        "    checked-by:\n      - must-contain: [seen]\n",
    );
}
