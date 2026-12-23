//! **A stale lock is refused** (docs/102 §8.6, plan §4.2): once a deployment
//! is locked, `pact check` refuses `serving/a-stale-lock` at its `lock.yaml`,
//! once for each input whose digest moved, that it now reads and the lock does
//! not name, or that is gone — each named with the digest the lock holds and
//! the digest it has now, at the input's own line, with the two ways out:
//! `pact check --lock deployments/<d>` makes a new revision, or the file is
//! restored. The deployment's own text, the compiler and the lock's version
//! are held the same way. `pact compile` refuses the same lock, printing
//! nothing; `pact check --lock` is never stood in the way of by the staleness
//! it mends, and makes a new revision; a deployment with no lock is never
//! stale and compiles unlocked.
//!
//! `checking_the_deployment_folder_finds_its_own_text_moved` waits for
//! `NOTES/requests-to-integration.md` R-S2-2 (`pact check <deployment
//! folder>` does not yet hold the deployment's own text to its lock).
//!
//! Mutations, measured:
//! - `lock::check` returning at once (`crates/pact-loader/src/serving/lock.rs`):
//!   `an_input_that_moved_is_named_with_both_digests_at_its_line`,
//!   `one_refusal_for_each_input_that_moved`,
//!   `an_input_it_now_reads_and_one_that_is_gone_are_named`,
//!   `a_lock_of_another_version_is_stale` and
//!   `checking_the_deployment_folder_finds_an_input_moved` fail (compile still
//!   refuses: its own comparison in the command line);
//! - `stale` leaving out the inputs only one side has:
//!   `an_input_it_now_reads_and_one_that_is_gone_are_named` fails;
//! - `stale` leaving out `lock-version`: `a_lock_of_another_version_is_stale` fails;
//! - `stale_revisions` returning nothing (`crates/pact-cli/src/serving/lock.rs`):
//!   `the_deployments_own_text_moved_is_named` and
//!   `a_lock_of_another_compiler_is_stale` fail;
//! - `write_locks` refusing on the deployment's own stale lock (no
//!   `mended_by_locking`): `locking_again_makes_a_new_revision` and
//!   `an_input_it_now_reads_and_one_that_is_gone_are_named` fail.

mod serving_support;

use pact_loader::serving::lock::{Lock, digest_of, print, read};
use serving_support::*;

const STALE: &str = "serving/a-stale-lock";
const LOCK: &str = "deployments/chat-b-pd/lock.yaml";

/// The worked catalogue, copied, with `chat-b-pd` locked (and no other
/// deployment).
fn locked() -> String {
    let copy = edited_example(&[]);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/chat-b-pd")]);
    assert!(r.ok(), "{}{}", r.stdout, r.stderr);
    copy
}

fn text(copy: &str, file: &str) -> String {
    std::fs::read_to_string(format!("{copy}/{file}")).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Change the first `from` in `file` of `copy` to `to` (it must be there).
fn edit(copy: &str, file: &str, from: &str, to: &str) {
    let t = text(copy, file);
    assert!(t.contains(from), "example drifted: {from:?} is not in {file}");
    std::fs::write(format!("{copy}/{file}"), t.replacen(from, to, 1)).unwrap();
}

/// The digest `lock.yaml` holds for `input`, and the line it is on.
fn held(copy: &str, input: &str) -> (String, usize) {
    let lock = text(copy, LOCK);
    for (i, line) in lock.lines().enumerate() {
        if let Some(rest) = line.trim().strip_prefix(&format!("\"{input}\": \"")) {
            return (rest.trim_end_matches('"').to_string(), i + 1);
        }
    }
    panic!("the lock names no '{input}':\n{lock}");
}

/// The written lock, changed by `change` and given the digest of what it
/// then holds — as `pact check --lock` of another `pact` would write it.
fn rewritten(copy: &str, change: impl Fn(&mut Lock)) {
    let body: String = text(copy, LOCK).lines().filter(|l| !l.starts_with('#')).map(|l| format!("  {l}\n")).collect();
    let doc = pact_doc::parse_yaml(&format!("lock:\n{body}"), camino::Utf8Path::new("deployment.yaml")).unwrap();
    let mut lock = read(&doc).unwrap();
    change(&mut lock);
    lock.digest = digest_of(&lock);
    std::fs::write(format!("{copy}/{LOCK}"), print(&lock)).unwrap();
}

/// The refusals under `rule` in what `pact check` printed, one block each.
fn blocks<'a>(stdout: &'a str, rule: &str) -> Vec<&'a str> {
    stdout.split("\n\n").filter(|b| b.contains(&format!("rule: {rule}"))).collect()
}

#[test]
fn an_input_that_moved_is_named_with_both_digests_at_its_line() {
    let copy = locked();
    let (was, line) = held(&copy, "engines/token-engine-b");
    edit(&copy, "engines/token-engine-b.yaml", "queue-depth: requests_waiting", "queue-depth: requests_queued");
    let out = check(&copy);
    assert_refused(&out, STALE);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 1, "{}", out.stdout);
    let b = said[0];
    assert!(b.contains("'engines/token-engine-b'"), "{b}");
    assert!(b.contains(&format!("at {was}, and it is now sha256:")), "{b}");
    assert!(b.contains(&format!("{LOCK}:{line}:")), "at the input's own line of the lock:\n{b}");
    assert!(b.contains("pact check --lock deployments/chat-b-pd"), "{b}");
    assert!(b.contains("restore 'engines/token-engine-b'"), "{b}");
    // Restored, the lock is fresh again.
    edit(&copy, "engines/token-engine-b.yaml", "queue-depth: requests_queued", "queue-depth: requests_waiting");
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn one_refusal_for_each_input_that_moved() {
    let copy = locked();
    edit(&copy, "engines/token-engine-b.yaml", "queue-depth: requests_waiting", "queue-depth: requests_queued");
    edit(&copy, "clusters/site-a/probed.yaml", "machine-08: {address: \"10.0.0.18\"", "machine-08: {address: \"10.0.0.28\"");
    edit(&copy, "catalog.yaml", "chat-model-b weights r1, tokenizer r1", "chat-model-b weights r2, tokenizer r1");
    let out = check(&copy);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 3, "{}", out.stdout);
    for (input, restore) in [
        ("catalog.yaml#models/chat-model-b", "restore the row 'chat-model-b' of `catalog.yaml`"),
        ("clusters/site-a", "restore 'clusters/site-a'"),
        ("engines/token-engine-b", "restore 'engines/token-engine-b'"),
    ] {
        let b = said.iter().find(|b| b.contains(&format!("'{input}'"))).unwrap_or_else(|| panic!("{input} is not named:\n{}", out.stdout));
        assert!(b.contains(restore), "{b}");
    }
}

#[test]
fn an_input_it_now_reads_and_one_that_is_gone_are_named() {
    let copy = locked();
    let substrate = text(&copy, "records/substrates/kubernetes.yaml");
    std::fs::write(format!("{copy}/records/substrates/second.yaml"), &substrate).unwrap();
    // A substrate no target it is locked for names is not read.
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    edit(&copy, "records/render-targets/lws.yaml", "substrate: kubernetes", "substrate: second");
    let out = check(&copy);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 2, "the target's record and the substrate it now names:\n{}", out.stdout);
    let b = said.iter().find(|b| b.contains("now reads 'records/substrates/second' (sha256:")).unwrap_or_else(|| panic!("{}", out.stdout));
    assert!(b.contains("which its lock does not name"), "{b}");

    // Locked with it, then it goes.
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/chat-b-pd")]);
    assert!(r.ok(), "{}", r.stderr);
    let (was, _) = held(&copy, "records/substrates/second");
    std::fs::remove_file(format!("{copy}/records/substrates/second.yaml")).unwrap();
    let out = check(&copy);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 1, "{}", out.stdout);
    assert!(said[0].contains(&format!("'records/substrates/second' at {was}, and it is gone")), "{}", said[0]);
}

#[test]
fn the_deployments_own_text_moved_is_named() {
    let copy = locked();
    let d = "deployments/chat-b-pd/deployment.yaml";
    edit(&copy, d, "at-most: 8,", "at-most: 9,");
    let out = check(&copy);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 1, "{}", out.stdout);
    assert!(said[0].contains("against 'deployment' at sha256:"), "{}", said[0]);
    assert!(said[0].contains(&format!("restore `{d}`")), "{}", said[0]);
    assert!(said[0].contains(&format!("{LOCK}:4:")), "at the lock's `deployment:` line:\n{}", said[0]);
    // A comment and a reflowed line are not a change of text.
    edit(&copy, d, "at-most: 9,", "at-most: 8,  ");
    edit(&copy, d, "cluster: site-a\n", "# placed on site A\ncluster: site-a\n");
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn a_lock_of_another_compiler_is_stale() {
    let copy = locked();
    rewritten(&copy, |l| l.compiler.digest = "sha256:0000".into());
    let out = check(&copy);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 1, "{}", out.stdout);
    assert!(said[0].contains("against 'compiler' at sha256:0000, and it is now sha256:"), "{}", said[0]);
    assert!(said[0].contains("check it with the `pact` that locked it"), "{}", said[0]);
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert_eq!((c.code, c.stdout.as_str()), (1, ""), "{}", c.stderr);
    assert_eq!(c.count(STALE), 1, "{}", c.stderr);
}

#[test]
fn a_lock_of_another_version_is_stale() {
    let copy = locked();
    rewritten(&copy, |l| l.lock_version = 2);
    let out = check(&copy);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 1, "{}", out.stdout);
    assert!(said[0].contains("locked with lock-version 2, and this `pact` writes lock-version 1"), "{}", said[0]);
}

#[test]
fn compile_refuses_a_stale_lock_and_prints_nothing() {
    let copy = locked();
    edit(&copy, "engines/token-engine-b.yaml", "queue-depth: requests_waiting", "queue-depth: requests_queued");
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert_eq!(c.code, 1, "{}", c.stdout);
    assert_eq!(c.stdout, "", "a refused compile prints no resolved deployment");
    assert_eq!(c.count(STALE), 1, "{}", c.stderr);
    assert!(c.stderr.contains("'engines/token-engine-b'"), "{}", c.stderr);
    // The catalogue compiled whole is refused for it too.
    let all = compile(&copy);
    assert_eq!((all.code, all.stdout.as_str()), (1, ""), "{}", all.stderr);
}

#[test]
fn locking_again_makes_a_new_revision() {
    let copy = locked();
    let old = compile(format!("{copy}/deployments/chat-b-pd")).json()["revision"]["lock"].clone();
    edit(&copy, "engines/token-engine-b.yaml", "queue-depth: requests_waiting", "queue-depth: requests_queued");
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/chat-b-pd")]);
    assert!(r.ok(), "the stale lock it mends refused it:\n{}", r.stderr);
    let new = r.stdout.trim().strip_prefix("locked deployments/chat-b-pd (").and_then(|s| s.split_once(')')).unwrap_or_else(|| panic!("{}", r.stdout)).0.to_string();
    assert_ne!(serde_json::Value::String(new.clone()), old);
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert!(c.ok(), "{}", c.stderr);
    assert_eq!(c.json()["revision"]["lock"], serde_json::Value::String(new));
    assert_eq!(c.json()["revision"]["locked"], true);
}

#[test]
fn a_deployment_with_no_lock_is_never_stale() {
    let copy = edited_example(&[("engines/token-engine-b.yaml", "queue-depth: requests_waiting", "queue-depth: requests_queued")]);
    assert_eq!(check(&copy).count(STALE), 0);
    let c = compile(format!("{copy}/deployments/chat-b-pd"));
    assert!(c.ok(), "{}", c.stderr);
    assert_eq!(c.json()["revision"]["locked"], false);
    assert_eq!(c.json()["revision"]["lock"], serde_json::Value::Null);
}

#[test]
fn checking_the_deployment_folder_finds_an_input_moved() {
    let copy = locked();
    edit(&copy, "engines/token-engine-b.yaml", "queue-depth: requests_waiting", "queue-depth: requests_queued");
    let out = check(format!("{copy}/deployments/chat-b-pd"));
    assert_refused(&out, STALE);
}

#[test]
fn checking_the_deployment_folder_finds_its_own_text_moved() {
    let copy = locked();
    edit(&copy, "deployments/chat-b-pd/deployment.yaml", "at-most: 8,", "at-most: 9,");
    let out = check(format!("{copy}/deployments/chat-b-pd"));
    assert_refused(&out, STALE);
}
