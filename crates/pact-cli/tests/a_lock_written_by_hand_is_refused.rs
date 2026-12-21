//! **A lock written by hand is refused** (docs/102 §8.6, plan §4.1):
//! `pact check --lock` writes a deployment's lock into `lock.yaml` beside
//! it, and that is the only lock read. `serving/a-lock-written-by-hand`
//! refuses a `lock:` written inside `deployment.yaml` (where `pact check
//! --lock` cannot mend it, so it refuses to lock until it is taken out), and
//! a `lock.yaml` whose `digest:` is not the digest of what it holds (which
//! `pact check --lock` writes again). `pact compile` refuses both. A lock
//! whose text was only reflowed — its lines in another order, its comment
//! gone — holds the same things and still reads.
//!
//! The hole: a lock is the record of which revision was checked. One typed
//! by hand, or one with a single digest typed over, would let a deployment
//! claim a revision nothing ever checked, and compile as locked.
//!
//! Mutations, measured (`crates/pact-loader/src/serving/lock.rs`):
//! - `by_hand` accepting a lock from any file: `a_lock_inside_the_deployment_file_is_refused`
//!   fails;
//! - `by_hand` not comparing the digest: `a_digest_typed_over_is_refused`
//!   and `an_input_typed_over_is_refused_and_named` fail;
//! - `mended_by_locking` (`crates/pact-cli/src/serving/lock.rs`) leaving
//!   `serving/a-lock-written-by-hand` out: `locking_again_mends_a_lock_changed_by_hand`
//!   fails.

mod serving_support;

use serving_support::*;

const BY_HAND: &str = "serving/a-lock-written-by-hand";
const STALE: &str = "serving/a-stale-lock";
const D: &str = "chat-b-pd";

fn locked() -> String {
    let copy = edited_example(&[]);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert!(r.ok(), "{}{}", r.stdout, r.stderr);
    copy
}

fn lock_file(copy: &str) -> String {
    format!("{copy}/deployments/{D}/lock.yaml")
}

fn refused_to_compile(copy: &str) -> Run {
    let c = compile(format!("{copy}/deployments/{D}"));
    assert_eq!((c.code, c.stdout.as_str()), (1, ""), "compiled as locked:\n{}", c.stderr);
    assert_eq!(c.count(BY_HAND), 1, "{}", c.stderr);
    c
}

/// The lock's text, with its header and its `digest:` line changed by `f`.
fn change_lock(copy: &str, f: impl Fn(&str) -> String) {
    let text = std::fs::read_to_string(lock_file(copy)).unwrap();
    std::fs::write(lock_file(copy), f(&text)).unwrap();
}

#[test]
fn a_lock_inside_the_deployment_file_is_refused() {
    let copy = locked();
    let lock = std::fs::read_to_string(lock_file(&copy)).unwrap();
    std::fs::remove_file(lock_file(&copy)).unwrap();
    let d = format!("{copy}/deployments/{D}/deployment.yaml");
    let mut text = std::fs::read_to_string(&d).unwrap();
    let lines = text.lines().count();
    text.push_str("lock:\n");
    for line in lock.lines().filter(|l| !l.starts_with('#')) {
        text.push_str(&format!("  {line}\n"));
    }
    std::fs::write(&d, text).unwrap();

    let out = check(&copy);
    assert_refused(&out, BY_HAND);
    assert_eq!(out.count(BY_HAND), 1, "{}", out.stdout);
    assert_eq!(out.count(STALE), 0, "one mistake, one message:\n{}", out.stdout);
    assert!(out.stdout.contains(&format!("deployments/{D}/deployment.yaml:{}:1", lines + 1)), "{}", out.stdout);
    assert!(out.stdout.contains(&format!("has its lock written in `deployments/{D}/deployment.yaml`")), "{}", out.stdout);
    assert!(out.stdout.contains("Take `lock:` out of"), "{}", out.stdout);
    refused_to_compile(&copy);

    // `pact check --lock` cannot mend it: the lock it wrote would be one of two.
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert_eq!(r.count(BY_HAND), 1, "{}", r.stderr);
    assert!(!std::path::Path::new(&lock_file(&copy)).exists(), "a lock was written beside one written by hand");
}

#[test]
fn a_digest_typed_over_is_refused() {
    let copy = locked();
    change_lock(&copy, |t| {
        let (head, digest) = t.rsplit_once("digest: \"sha256:").unwrap();
        // Another first digit, whatever the digest starts with.
        let other = if digest.starts_with('0') { '1' } else { '0' };
        format!("{head}digest: \"sha256:{other}{}", &digest[1..])
    });
    let out = check(&copy);
    assert_refused(&out, BY_HAND);
    assert_eq!(out.count(STALE), 0, "nothing it names moved:\n{}", out.stdout);
    let last = std::fs::read_to_string(lock_file(&copy)).unwrap().lines().count();
    assert!(out.stdout.contains(&format!("deployments/{D}/lock.yaml:{last}:1")), "at the `digest:` line:\n{}", out.stdout);
    assert!(out.stdout.contains("it was changed after `pact check --lock` wrote it"), "{}", out.stdout);
    refused_to_compile(&copy);
}

#[test]
fn an_input_typed_over_is_refused_and_named() {
    let copy = locked();
    change_lock(&copy, |t| {
        let at = t.find("\"engines/token-engine-b\": \"sha256:").unwrap() + "\"engines/token-engine-b\": \"sha256:".len();
        // Another first digit, whatever the digest starts with.
        let other = if t[at..].starts_with('0') { '1' } else { '0' };
        format!("{}{other}{}", &t[..at], &t[at + 1..])
    });
    let out = check(&copy);
    assert_refused(&out, BY_HAND);
    assert_eq!(out.count(BY_HAND), 1, "{}", out.stdout);
    assert_eq!(out.count(STALE), 1, "and the input it no longer matches:\n{}", out.stdout);
    assert!(out.stdout.contains("'engines/token-engine-b'"), "{}", out.stdout);
    refused_to_compile(&copy);
}

#[test]
fn locking_again_mends_a_lock_changed_by_hand() {
    let copy = locked();
    let before = std::fs::read_to_string(lock_file(&copy)).unwrap();
    change_lock(&copy, |t| t.replacen("\"engines/token-engine-b\": \"sha256:", "\"engines/token-engine-b\": \"sha256:0", 1));
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert!(r.ok(), "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(lock_file(&copy)).unwrap(), before, "the lock written again is the lock it was");
    assert_clean(&check_with(&["--deny-warnings"], &copy));
}

#[test]
fn a_lock_only_reflowed_still_reads() {
    let copy = locked();
    let before = compile(format!("{copy}/deployments/{D}"));
    change_lock(&copy, |t| {
        let mut inputs: Vec<&str> = t.lines().filter(|l| l.starts_with("  \"")).collect();
        inputs.reverse();
        let rest: Vec<&str> = t.lines().filter(|l| !l.starts_with('#') && !l.starts_with("  \"")).collect();
        let mut out = String::new();
        for l in rest {
            out.push_str(l);
            out.push('\n');
            if l == "inputs:" {
                for i in &inputs {
                    out.push_str(&i.replace('"', "'"));
                    out.push('\n');
                }
            }
        }
        out
    });
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    let after = compile(format!("{copy}/deployments/{D}"));
    assert!(after.ok(), "{}", after.stderr);
    assert_eq!(before.json()["revision"], after.json()["revision"]);
}

/// A `lock.yaml` that is there and is no file is refused for what it is: a
/// folder was taken for no lock (the deployment then rendered unlocked), and
/// a link for an empty one. Mutation, measured: the `symlink_metadata` test
/// of `compile_one` (`crates/pact-cli/src/serving/mod.rs`) taken out fails
/// this test.
#[test]
fn a_lock_that_is_no_file_is_refused() {
    let copy = locked();
    let text = std::fs::read_to_string(lock_file(&copy)).unwrap();
    std::fs::remove_file(lock_file(&copy)).unwrap();
    std::fs::create_dir(lock_file(&copy)).unwrap();
    let c = refused_to_compile(&copy);
    assert!(c.stderr.contains("is a folder"), "{}", c.stderr);
    let r = render(format!("{copy}/deployments/{D}"), &["--target", "lws"]);
    assert_ne!(r.code, 0, "rendered unlocked past a folder named lock.yaml:\n{}", r.stdout);
    #[cfg(unix)]
    {
        std::fs::remove_dir(lock_file(&copy)).unwrap();
        let kept = format!("{copy}/kept-lock.yaml");
        std::fs::write(&kept, &text).unwrap();
        std::os::unix::fs::symlink(&kept, lock_file(&copy)).unwrap();
        let c = refused_to_compile(&copy);
        assert!(c.stderr.contains("is a link"), "{}", c.stderr);
    }
    let _ = text;
}
