//! `alias:` — the name the host that wrote a tree gives what each entity stands
//! for in its own records, so a tree it exported finds the same things again
//! when it is read back. On an agent, a resource, a skill (in `SKILL.md`), a
//! policy, an interceptor and a port; and a `model:` entry may be `{id, alias}`.
//! PACT resolves nothing by an alias, and a plain `model: <id>` means exactly
//! what it meant.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

const AGENT: &str = "name: Desk\nalias: refund-desk-prod\ndescription: Sorts tickets.\n\
instructions: Sort the ticket.\nuses: [tickets, triage]\npolicy: approvals\n\
interceptors: [hide-cards]\n";

/// A workspace with an alias on every kind that takes one, and the agent's
/// `model:` written as given.
fn tree(name: &str, model: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-alias-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let files = [
        ("workspace.yaml", "name: Aliases\ndescription: A probe.\nallow-egress: []\n".to_string()),
        ("agents/desk/agent.yaml", format!("{AGENT}{model}")),
        (
            "tools/tickets.yaml",
            "description: The ticket system.\nconnect: tickets-server\nactions:\n  reply:\n    \
             description: Reply to a ticket.\n"
                .to_string(),
        ),
        (
            "resources/tickets-server.yaml",
            "resource-kind: mcp-server\ndescription: The ticket server.\nendpoint: host/zendesk\n\
             alias: zendesk\nauth: {by-reference: host/zendesk-credential}\n"
                .to_string(),
        ),
        (
            "skills/triage/SKILL.md",
            "---\nname: triage\nalias: triage-v2\ndescription: How to sort a ticket.\n---\nSort it.\n"
                .to_string(),
        ),
        (
            "policies/approvals.yaml",
            "alias: approvals-bud\nask-a-person:\n  - when: [{tool: tickets/reply}]\n    \
             because: a person sees every reply\n    question: ok-to-send\n"
                .to_string(),
        ),
        (
            "questions/ok-to-send.yaml",
            "description: Sending a reply.\nsays: Send this reply?\nanswer: {approved: yes or no}\n\
             asked-of: [support-leads]\nanswer-within: 30m\nif-nobody-answers: decline\n"
                .to_string(),
        ),
        (
            "interceptors/hide-cards.yaml",
            "description: Hides card numbers.\nalias: pii-redaction\nwhen: step.message.before\n\
             may: [hide-values]\nrules:\n  - anything that looks like a card number\n"
                .to_string(),
        ),
        (
            "ports/new-ticket.yaml",
            "description: A new ticket.\nkind: event\nthrough: zendesk\nalias: Zendesk prod\n\
             category: tickets\narrives-as: [ticket.created]\nanswers: desk\n"
                .to_string(),
        ),
        (
            "models/catalog.yaml",
            "version: 1\nmodels:\n  nomic-embed-text:\n    kind: embedding\n    \
             served-by: [{runtime: ollama, endpoint: local}]\n"
                .to_string(),
        ),
    ];
    for (path, body) in files {
        let p = dst.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    dst
}

/// Exit code and every rule the check reported, notes aside.
fn rules(dst: &std::path::Path) -> (i32, Vec<String>) {
    let out = pact()
        .args(["check", "--json", "--deny-warnings", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let rules = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] != "note")
        .map(|d| d["rule"].as_str().unwrap().to_string())
        .collect();
    (out.status.code().unwrap_or(-1), rules)
}

const LONG: &str =
    "model:\n  - {id: qwen2.5-14b-instruct, alias: prod-14b}\n  - qwen2.5-7b-instruct\n";

#[test]
fn an_alias_on_every_kind_and_a_long_model_entry_check_clean_and_reach_the_document() {
    let dst = tree("every-kind", LONG);
    assert_eq!(rules(&dst), (0, vec![]));
    let out = pact()
        .args(["show", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["agents"]["desk"]["alias"], "refund-desk-prod");
    assert_eq!(
        doc["agents"]["desk"]["model"],
        serde_json::json!([{"id": "qwen2.5-14b-instruct", "alias": "prod-14b"}, "qwen2.5-7b-instruct"])
    );
    assert_eq!(doc["resources"]["tickets-server"]["alias"], "zendesk");
    assert_eq!(doc["skills"]["triage"]["alias"], "triage-v2");
    assert_eq!(doc["policies"]["approvals"]["alias"], "approvals-bud");
    assert_eq!(doc["interceptors"]["hide-cards"]["alias"], "pii-redaction");
    assert_eq!(doc["ports"]["new-ticket"]["alias"], "Zendesk prod");
}

#[test]
fn a_plain_model_id_still_means_what_it_meant() {
    let dst = tree("plain", "model: qwen2.5-7b-instruct\n");
    assert_eq!(rules(&dst), (0, vec![]));
    let out = pact()
        .args(["discover", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let inventory: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(inventory[0]["agents"][0]["model"], "qwen2.5-7b-instruct");

    let long = tree("long-discovered", LONG);
    let out = pact()
        .args(["discover", long.to_str().unwrap()])
        .output()
        .expect("runs");
    let inventory: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        inventory[0]["agents"][0]["models"],
        serde_json::json!(["qwen2.5-14b-instruct", "qwen2.5-7b-instruct"]),
        "the inventory lists the ids a long entry pins, in order"
    );
}

#[test]
fn the_id_of_a_long_entry_is_held_exactly_as_a_plain_id_is() {
    for (model, rule) in [
        (
            "model:\n  - {id: qwen2.5-14b-instrukt, alias: x}\n",
            "schema/no-such-name",
        ),
        (
            "model:\n  - {id: claude-opus-5, alias: x}\n",
            "loader/leaves-the-box",
        ),
        (
            "model:\n  - {id: nomic-embed-text, alias: x}\n",
            "loader/the-wrong-kind-of-model",
        ),
        ("model:\n  - {alias: x}\n", "schema/missing-field"),
        (
            "model:\n  - {id: qwen2.5-7b-instruct, alais: x}\n",
            "schema/unknown-field",
        ),
    ] {
        let dst = tree("held", model);
        let (code, said) = rules(&dst);
        assert_eq!(code, 1, "{model}: {said:?}");
        assert!(said.contains(&rule.to_string()), "{model}: {said:?}");
    }
}
