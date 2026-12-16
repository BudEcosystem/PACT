//! `policy-settings:` — how each policy or interceptor covering an agent is
//! applied to it: `mode:`, `callers:`, `when:` and `asks:` (P26), keyed
//! by the rule file's name, and held to the files that really cover the agent.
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

/// The worked example with `agents/fraud-checker/agent.yaml`'s settings
/// replaced by `settings`.
fn desk_with(name: &str, settings: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-settings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    copy(&repo().join("examples/refund-desk"), &dst);
    let agent = dst.join("agents/fraud-checker/agent.yaml");
    let text = std::fs::read_to_string(&agent).unwrap();
    let kept = text.split("\npolicy-settings:").next().unwrap().to_string();
    std::fs::write(&agent, format!("{kept}\npolicy-settings:\n{settings}")).unwrap();
    dst
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

fn rules(dst: &Path) -> (i32, Vec<(String, String)>) {
    let out = pact()
        .args(["check", "--json", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let rules = report["diagnostics"]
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
        .collect();
    (out.status.code().unwrap_or(-1), rules)
}

#[test]
fn the_worked_example_says_how_each_rule_applies_to_each_agent() {
    let out = pact()
        .args([
            "show",
            repo().join("examples/refund-desk").to_str().unwrap(),
        ])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let desk = &doc["agents"]["refund-desk"]["policy-settings"];
    assert_eq!(desk["approvals"]["mode"], "enforce");
    assert_eq!(
        desk["approvals"]["callers"],
        serde_json::json!(["end-users", "events"])
    );
    assert_eq!(
        doc["questions"]["is-this-ok"]["remember-approval"], "no",
        "whether a yes is kept is the question's, kept as written (P26)"
    );
    assert_eq!(
        desk["stop-runaway-refunds"]["when"],
        serde_json::json!([{"fact": "channel", "op": "eq", "value": "slack"}])
    );
    for agent in ["refund-desk", "fraud-checker", "policy-checker"] {
        assert!(
            doc["agents"][agent]["policy-settings"]["approvals"].is_object(),
            "every agent has an entry for `approvals`, which covers it through every-agent"
        );
    }
}

#[test]
fn a_setting_for_a_rule_that_does_not_cover_the_agent_is_refused() {
    let dst = desk_with(
        "not-covering",
        "  stop-runaway-refunds:\n    mode: observe\n",
    );
    let (code, said) = rules(&dst);
    assert_eq!(code, 1, "{said:?}");
    let (rule, message) = &said[0];
    assert_eq!(rule, "loader/a-setting-for-a-rule-that-does-not-cover-it");
    assert!(
        message.contains("approvals, redact-card-numbers"),
        "the files that do cover it are named: {message}"
    );

    let dst = desk_with("nothing", "  approvls:\n    mode: observe\n");
    let (code, said) = rules(&dst);
    assert_eq!(code, 1);
    assert_eq!(said[0].0, "schema/no-such-name", "{said:?}");
}

#[test]
fn each_line_of_a_setting_is_held_to_its_words() {
    for (setting, rule) in [
        ("  approvals:\n    mode: shadow\n", "schema/wrong-type"),
        (
            "  approvals:\n    callers: [customers]\n",
            "schema/wrong-type",
        ),
        (
            "  approvals:\n    when:\n      - {op: eq, value: slack}\n",
            "schema/missing-field",
        ),
        (
            "  approvals:\n    asks: nobody-wrote-this\n",
            "schema/no-such-name",
        ),
        (
            "  approvals:\n    remember-approval: no\n",
            "schema/unknown-field",
        ),
        ("  approvals:\n    moed: observe\n", "schema/unknown-field"),
    ] {
        let (code, said) = rules(&desk_with("lines", setting));
        assert_eq!(code, 1, "{setting}: {said:?}");
        assert!(said.iter().any(|(r, _)| r == rule), "{setting}: {said:?}");
    }
    let ok =
        "  approvals:\n    mode: off\n    when:\n      - {fact: user.role, presence: present}\n";
    let (code, said) = rules(&desk_with("ok", ok));
    assert_eq!((code, said.len()), (0, 0), "{said:?}");
}
