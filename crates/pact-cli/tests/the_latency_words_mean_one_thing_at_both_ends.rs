//! The latency words mean one thing at both ends (docs/101 test 19, §4.9).
//!
//! A deployment's `promises.first-reply-within` and an agent's
//! `limits.first-reply-within` are the same word, and an agent is bound to a
//! deployment by comparing them. If the two were read by two readers, one
//! length of time could mean two things — the defect
//! `a_duration_means_what_the_help_says.rs` records, where a second reader took
//! `1m30s` as one second. Both fields are typed `duration` in
//! `spec/schema.yaml`, and there is no second reader: the serving checks read
//! a length of time through `pact_schema::coerce` (`Ty::Duration`) alone.
//!
//! This holds the two ends to each other through the binary: every spelling
//! below is written in both places, and the checker must accept or refuse it
//! the same way (the same rules, at the same severity), and `pact show` must
//! give back the same value.
//!
//! Mutation, measured (through `pact check --unsafe-spec` with a copy of
//! `spec/schema.yaml`): give `serving-promise.first-reply-within` a reader of
//! its own (`type: text`) and the deployment loads `soon`, `90` and `0s`
//! cleanly while the agent refuses each of them, so
//! `a_spelling_is_read_the_same_at_both_ends` fails.

mod serving_support;
use serving_support::*;

const AGENT: (&str, &str) = ("serving-latency", "agents/desk/agent.yaml");
const DEPLOYMENT: (&str, &str) = ("serving-families", "deployments/chat-a/deployment.yaml");
const LINE: &str = "first-reply-within: 1s";

/// Spellings that read as a length of time, and spellings that do not.
const SPELLINGS: &[&str] = &[
    "1s",
    "500ms",
    "1m30s",
    "\"1m 30s\"",
    "\"2 minutes\"",
    "1d",
    "30S",
    "1.5s",
    "0s",
    "90",
    "soon",
    "\"1 fortnight\"",
    "99999999999999999999h",
];

fn written(at: (&str, &str), spelling: &str) -> String {
    edited(at.0, at.1, LINE, &format!("first-reply-within: {spelling}"))
}

fn shown(path: &str, field: &[&str]) -> Option<serde_json::Value> {
    let out = pact().arg("show").arg(path).output().unwrap();
    if !out.status.success() {
        return None;
    }
    let mut v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for k in field {
        v = v.get(*k)?.clone();
    }
    Some(v)
}

#[test]
fn both_ends_check_clean_as_written() {
    assert_clean(&check(tree(AGENT.0)));
    assert_clean(&check(tree(DEPLOYMENT.0)));
}

#[test]
fn a_spelling_is_read_the_same_at_both_ends() {
    let mut refused = 0;
    for spelling in SPELLINGS {
        let (agent, deployment) = (written(AGENT, spelling), written(DEPLOYMENT, spelling));
        let (a, d) = (check(&agent), check(&deployment));
        assert_eq!(a.ok, d.ok, "{spelling}: agent said\n{}\ndeployment said\n{}", a.stdout, d.stdout);
        assert_eq!(a.told, d.told, "{spelling}: agent said\n{}\ndeployment said\n{}", a.stdout, d.stdout);
        if !a.ok {
            refused += 1;
            continue;
        }
        let shown_agent = shown(&agent, &["agents", "desk", "limits", "first-reply-within"]);
        let shown_deployment = shown(
            &deployment,
            &["deployments", "chat-a", "promises", "first-reply-within"],
        );
        assert!(shown_agent.is_some(), "{spelling}");
        assert_eq!(shown_agent, shown_deployment, "{spelling}");
    }
    assert!(refused >= 4, "the list must hold spellings both ends refuse");
}
