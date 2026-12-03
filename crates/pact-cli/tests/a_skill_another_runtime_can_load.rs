//! A skill is the Agent Skills layout — a folder holding `SKILL.md` — so a
//! skill written for another runtime loads here with the lines that runtime
//! reads, and a skill written here is told when its name would be refused
//! there.
//!
//! Each case runs the real binary over files on disk.

use std::path::PathBuf;
use std::process::Command;

fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

/// A one-agent workspace using one skill, `skills/<folder>/SKILL.md`.
fn tree(name: &str, folder: &str, front: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-skill-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(dst.join("agents/desk")).unwrap();
    std::fs::create_dir_all(dst.join("skills").join(folder)).unwrap();
    std::fs::write(
        dst.join("workspace.yaml"),
        "name: Skills\ndescription: A probe.\nallow-egress: []\n",
    )
    .unwrap();
    std::fs::write(
        dst.join("agents/desk/agent.yaml"),
        format!("description: Sorts tickets.\ninstructions: Sort the ticket.\nuses: [{folder}]\n"),
    )
    .unwrap();
    std::fs::write(
        dst.join("skills").join(folder).join("SKILL.md"),
        format!("---\n{front}---\nSort it by its code.\n"),
    )
    .unwrap();
    dst
}

fn check(dst: &std::path::Path) -> (bool, String) {
    let out = pact()
        .args(["check", "--deny-warnings", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn a_skill_md_with_the_agent_skills_keys_checks_clean_and_keeps_them() {
    let dst = tree(
        "keys",
        "triage",
        "name: triage\ndescription: How to sort a ticket.\nlicense: Apache-2.0\n\
         compatibility: Needs network access to the ticket system.\n\
         metadata:\n  author: support-ops\n  version: 1.2\nallowed-tools: Read Grep\n",
    );
    let (ok, out) = check(&dst);
    assert!(ok, "{out}");
    let shown = pact()
        .args(["show", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let doc: serde_json::Value = serde_json::from_slice(&shown.stdout).unwrap();
    let skill = &doc["skills"]["triage"];
    assert_eq!(skill["license"], "Apache-2.0");
    assert_eq!(skill["metadata"]["author"], "support-ops");
    assert_eq!(skill["allowed-tools"], "Read Grep");
    assert_eq!(
        skill["compatibility"],
        "Needs network access to the ticket system."
    );
}

#[test]
fn a_name_an_agent_skills_runtime_refuses_is_a_warning_with_the_name_it_takes() {
    let dst = tree(
        "named",
        "triage",
        "name: Ticket Triage\ndescription: How to sort a ticket.\n",
    );
    let (ok, out) = check(&dst);
    assert!(!ok, "--deny-warnings fails on it:\n{out}");
    assert!(
        out.contains("rule: loader/not-an-agent-skills-name"),
        "{out}"
    );
    assert!(out.contains("Write `name: ticket-triage`."), "{out}");

    let dst = tree(
        "folder",
        "Ticket_Triage",
        "description: How to sort a ticket.\n",
    );
    let (_, out) = check(&dst);
    assert!(
        out.contains("Rename its folder to `skills/ticket-triage/`"),
        "with no `name:`, the folder is the name: {out}"
    );
    let plain = pact()
        .args(["check", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    assert!(plain.status.success(), "a warning, not a refusal");
}
