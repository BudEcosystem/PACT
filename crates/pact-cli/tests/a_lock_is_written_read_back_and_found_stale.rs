//! **The revision lock's common case** (plan §4): `pact check --lock` writes
//! `lock.yaml` beside a deployment, the catalogue then checks clean and the
//! deployment compiles as locked; an edit to an input makes the lock stale,
//! and an edit to a file it does not read leaves it fresh. (S2 holds the
//! rest: determinism across copies, package upgrades, a lock written by
//! hand.)
//!
//! Mutations, measured: `lock::inputs` leaving out the engines
//! (`crates/pact-loader/src/serving/lock.rs`): `an_edit_to_what_it_reads_makes_the_lock_stale`
//! fails; `lock::inputs` adding every engine of the catalogue:
//! `an_edit_to_what_it_does_not_read_leaves_the_lock_fresh` fails.

mod serving_support;

use serving_support::*;

fn locked() -> String {
    let copy = edited_example(&[]);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/chat-b-pd")]);
    assert!(r.ok(), "{}{}", r.stdout, r.stderr);
    assert!(r.stdout.starts_with("locked deployments/chat-b-pd (sha256:"), "{}", r.stdout);
    copy
}

#[test]
fn a_written_lock_reads_back_fresh() {
    let copy = locked();
    let text = std::fs::read_to_string(format!("{copy}/deployments/chat-b-pd/lock.yaml")).unwrap();
    assert!(text.starts_with("# Written by `pact check --lock`."));
    assert!(text.contains("\"engines/token-engine-b\": \"sha256:"));
    assert!(!text.contains("engines/token-engine-a"), "an engine it does not run is not an input");
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert!(c.ok(), "{}", c.stderr);
    assert_eq!(c.json()["revision"]["locked"], true);
}

#[test]
fn an_edit_to_what_it_reads_makes_the_lock_stale() {
    let copy = locked();
    let engine = format!("{copy}/engines/token-engine-b.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    std::fs::write(&engine, text.replacen("queue-depth: requests_waiting", "queue-depth: requests_queued", 1)).unwrap();
    assert_refused(&check(&copy), "serving/a-stale-lock");
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert_eq!(c.code, 1);
    assert_eq!(c.count("serving/a-stale-lock"), 1, "{}", c.stderr);
    assert!(c.stderr.contains("engines/token-engine-b"));
}

#[test]
fn an_edit_to_what_it_does_not_read_leaves_the_lock_fresh() {
    let copy = locked();
    let engine = format!("{copy}/engines/token-engine-a.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    std::fs::write(&engine, text.replacen("queue-depth: requests_waiting", "queue-depth: requests_queued", 1)).unwrap();
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert!(c.ok(), "{}", c.stderr);
}

#[test]
fn an_edit_to_the_deployment_itself_makes_the_lock_stale() {
    let copy = locked();
    let d = format!("{copy}/deployments/chat-b-pd/deployment.yaml");
    let text = std::fs::read_to_string(&d).unwrap();
    std::fs::write(&d, text.replacen("at-most: 8,", "at-most: 9,", 1)).unwrap();
    let out = check(&copy);
    assert_refused(&out, "serving/a-stale-lock");
}
