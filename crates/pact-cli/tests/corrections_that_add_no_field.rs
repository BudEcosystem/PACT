//! Corrections that add no field: a timer answering an agent says which zone
//! its time is in, and a skill's rules are counted when its body is split
//! across files. (The shipped question asking `the-requester` is held where the
//! one-line gate is, `a_gate_written_in_one_line.rs`.)
//!
//! Each case runs the real binary over files on disk.

use std::path::PathBuf;
use std::process::Command;

fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

/// A one-agent workspace with the given files beside it.
fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-fixes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let base = [
        (
            "workspace.yaml",
            "name: Fixes\ndescription: A probe.\nallow-egress: []\n",
        ),
        (
            "agents/desk/agent.yaml",
            "description: Answers.\ninstructions: Answer the question.\n",
        ),
    ];
    for (path, body) in base.iter().chain(files) {
        let p = dst.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    dst
}

fn said(args: &[&str]) -> (bool, String) {
    let out = pact().args(args).output().expect("runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

#[test]
fn a_timer_answering_an_agent_says_which_zone_its_time_is_in() {
    let port = "description: Weekly.\nevery: Friday at 4pm\nanswers: desk\nsays: Summarise.\n";
    let dst = tree("no-zone", &[("ports/weekly.yaml", port)]);
    let (ok, out) = said(&["check", dst.to_str().unwrap()]);
    assert!(!ok, "{out}");
    assert!(out.contains("rule: loader/a-time-with-no-zone"), "{out}");

    let zoned = format!("{port}in-time-zone: Europe/London\n");
    let dst = tree("zoned", &[("ports/weekly.yaml", &zoned)]);
    let (ok, out) = said(&["check", "--deny-warnings", dst.to_str().unwrap()]);
    assert!(ok, "{out}");

    let every = "description: Often.\nevery: every 10 minutes\nanswers: desk\nsays: Look.\n";
    let dst = tree("interval", &[("ports/often.yaml", every)]);
    let (ok, out) = said(&["check", dst.to_str().unwrap()]);
    assert!(
        ok,
        "an interval names no time of day, so no zone is owed:\n{out}"
    );
}

#[test]
fn a_skills_rules_are_counted_when_its_body_is_a_folder() {
    let dst = tree(
        "folder",
        &[
            (
                "skills/triage/skill.yaml",
                "description: How to sort a ticket.\n",
            ),
            (
                "skills/triage/content/01-intro.md",
                "# Triage\n\nRead the ticket.\n",
            ),
            (
                "skills/triage/content/02-rules.md",
                "## Rules\n\n- Never close a ticket.\n- Always tag it.\n- Ask when unsure.\n",
            ),
        ],
    );
    let agent = dst.join("agents/desk/agent.yaml");
    std::fs::write(
        &agent,
        "description: Answers.\ninstructions: Answer the question.\nuses: [triage]\n",
    )
    .unwrap();
    let (ok, out) = said(&["check", dst.to_str().unwrap()]);
    assert!(ok, "{out}");
    assert!(
        out.contains("'triage' holds 3 written rules under `## Rules`"),
        "the rules in the second file are rules:\n{out}"
    );
}
