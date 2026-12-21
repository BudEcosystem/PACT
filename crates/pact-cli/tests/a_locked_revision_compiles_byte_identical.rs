//! **A locked revision compiles to the same bytes** (docs/102 §8.6, plan
//! §4.2, §11): the worked catalogue, locked and compiled, gives the same
//! `lock.yaml` for every deployment and the same `pact compile` output — the
//! same `digest` included — run twice; from a copy in another folder, named
//! by a relative path from there; from a copy whose files were written in the
//! reverse order; and from a copy whose map keys were written in another
//! order (two pools swapped, two works swapped in a deployment and in a
//! package, and the keys of a flow map reversed). No absolute path reaches a
//! lock or the output.
//!
//! The hole: a revision is `(deployment digest, lock digest)`, and a rollout,
//! a rollback and the trace all name it. A lock or an output that moved with
//! the folder, the order a folder lists its files in, a hash map's iteration
//! or the clock would give one revision two names, and a lock written on one
//! machine would read as stale on the next.
//!
//! `a_copy_with_its_keys_reordered_compiles_to_the_same_bytes` waits for
//! `NOTES/requests-to-integration.md` R-S2-1: the resolved deployment prints
//! each node's provenance as `file:line:col`, and swapping two pools moves
//! their lines. The lock of that copy is already the same bytes
//! (`a_copy_with_its_keys_reordered_is_locked_to_the_same_bytes`).
//!
//! Mutations, measured (in `crates/pact-loader/src/serving/lock.rs`):
//! - `print` writing the inputs from a `std::collections::HashMap` (its order
//!   random per process): `two_runs_print_the_same_bytes` (locking again
//!   moves the lock) and every copy test fail on the lock text;
//! - `deployment_digest` adding the deployment's file as the loader named it
//!   (`authored.span.file`): `nothing_absolute_reaches_a_lock_or_the_output`
//!   and every copy test fail;
//! - `inputs` keying each engine by its file as the loader named it rather
//!   than `engines/<e>`: `nothing_absolute_reaches_a_lock_or_the_output` and
//!   every copy test fail.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

/// Every file under `dir`, by path relative to it, sorted.
fn files_of(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.push(p.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// The deployments of the worked catalogue, by folder name, sorted.
fn deployments() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(example().join("deployments"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("deployment.yaml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// `pact check --lock <path>` from `cwd`, which must lock every deployment.
fn lock_in(cwd: Option<&Path>, path: &str) {
    let r = run_in(cwd, &["check", "--lock", path]);
    assert!(r.ok(), "locking {path} was refused:\n{}{}", r.stdout, r.stderr);
    assert_eq!(r.stdout.lines().filter(|l| l.starts_with("locked deployments/")).count(), deployments().len(), "{}", r.stdout);
}

/// `pact compile <path>` from `cwd`, which must compile every deployment.
fn compile_in(cwd: Option<&Path>, path: &str) -> Run {
    let r = run_in(cwd, &["compile", path]);
    assert!(r.ok(), "compiling {path} was refused:\n{}", r.stderr);
    r
}

/// Every deployment's `lock.yaml` under `root`, by deployment.
fn locks(root: &Path) -> Vec<(String, String)> {
    deployments()
        .into_iter()
        .map(|d| {
            let text = std::fs::read_to_string(root.join("deployments").join(&d).join("lock.yaml")).unwrap_or_else(|e| panic!("{d}: {e}"));
            (d, text)
        })
        .collect()
}

/// The worked catalogue, copied and locked from the repository, and what
/// compiling it prints.
fn base() -> (PathBuf, Run) {
    let root = PathBuf::from(edited_example(&[]));
    lock_in(None, &root.to_string_lossy());
    let out = compile_in(None, &root.to_string_lossy());
    (root, out)
}

/// The same bytes: the same locks, the same output, every deployment locked,
/// and each with the same `digest` (said first, so a failure names it).
fn same(base: &(PathBuf, Run), root: &Path, out: &Run) {
    let (a, b) = (base.0.as_path(), root);
    for ((d, was), (_, now)) in locks(a).iter().zip(locks(b).iter()) {
        assert_eq!(was, now, "deployments/{d}/lock.yaml differs between {} and {}", a.display(), b.display());
    }
    let (was, now) = (base.1.json(), out.json());
    for d in deployments() {
        assert_eq!(was[&d]["revision"]["locked"], true, "{d} is not compiled as locked");
        assert_eq!(was[&d]["digest"], now[&d]["digest"], "{d}'s digest differs");
    }
    assert_eq!(base.1.stdout, out.stdout, "the output differs");
}

#[test]
fn two_runs_print_the_same_bytes() {
    let b = base();
    let again = compile_in(None, &b.0.to_string_lossy());
    same(&b, &b.0, &again);
    // Locking again changes no lock.
    let before = locks(&b.0);
    lock_in(None, &b.0.to_string_lossy());
    assert_eq!(before, locks(&b.0));
}

#[test]
fn a_copy_in_another_folder_locks_and_compiles_to_the_same_bytes() {
    let b = base();
    // Deeper, under another name, and named by a relative path from where
    // `pact` runs.
    let parent = fresh("elsewhere").join("a").join("longer").join("way");
    let root = parent.join("serving");
    copy_tree(&example(), &root);
    lock_in(Some(&parent), "serving");
    let out = compile_in(Some(&parent), "serving");
    same(&b, &root, &out);
    // A deployment named by its folder prints the catalogue's entry for it.
    let one = compile_in(Some(&parent), "serving/deployments/chat-b-pd");
    assert_eq!(one.json(), b.1.json()["chat-b-pd"]);
}

#[test]
fn a_copy_written_in_reverse_order_locks_and_compiles_to_the_same_bytes() {
    let b = base();
    let root = fresh("reversed").join("serving");
    let mut all = files_of(&example());
    all.reverse();
    for rel in all {
        let to = root.join(&rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, std::fs::read(example().join(&rel)).unwrap()).unwrap();
    }
    lock_in(None, &root.to_string_lossy());
    let out = compile_in(None, &root.to_string_lossy());
    same(&b, &root, &out);
}

/// Swap two adjacent blocks of `file` under `root` (each must be there, the
/// first right before the second).
fn swap(root: &Path, file: &str, first: &str, second: &str) {
    let p = root.join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    let both = format!("{first}{second}");
    assert!(text.contains(&both), "example drifted: the blocks to swap are not in {file}");
    std::fs::write(&p, text.replacen(&both, &format!("{second}{first}"), 1)).unwrap();
}

/// The worked catalogue with its keys written in another order, and nothing
/// else changed.
fn reordered() -> PathBuf {
    let root = fresh("reordered").join("serving");
    copy_tree(&example(), &root);
    let pool = |p: &str| {
        format!(
            "  {p}:\n    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {{devices-per-pod: 2, parallel: {{tp: 2}}}}\n    runs-on: {{devices: [{{class: gpu-80g}}]}}\n"
        )
    };
    swap(&root, "deployments/chat-b-pd/deployment.yaml", &pool("readers"), &pool("writers"));
    let read = "  read-prompt: {kind: prefill, counted-in: tokens, hands-on-every: request}\n";
    let write = "  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}\n";
    swap(&root, "deployments/chat-pp2/deployment.yaml", read, write);
    swap(&root, "packages/pd-split/2/package.yaml", &format!("  {read}"), &format!("  {write}"));
    // A flow map's keys, reversed.
    let p = root.join("deployments/chat-pp2/deployment.yaml");
    let text = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, text.replacen("{kind: prefill, counted-in: tokens, hands-on-every: request}", "{hands-on-every: request, counted-in: tokens, kind: prefill}", 1)).unwrap();
    root
}

#[test]
fn a_copy_with_its_keys_reordered_is_locked_to_the_same_bytes() {
    let b = base();
    let root = reordered();
    lock_in(None, &root.to_string_lossy());
    for ((d, was), (_, now)) in locks(&b.0).iter().zip(locks(&root).iter()) {
        assert_eq!(was, now, "deployments/{d}/lock.yaml moved with the order its keys were written in");
    }
}

#[test]
fn a_copy_with_its_keys_reordered_compiles_to_the_same_bytes() {
    let b = base();
    let root = reordered();
    lock_in(None, &root.to_string_lossy());
    let out = compile_in(None, &root.to_string_lossy());
    same(&b, &root, &out);
}

#[test]
fn nothing_absolute_reaches_a_lock_or_the_output() {
    let (root, out) = base();
    let mut said = out.stdout.clone();
    for (_, text) in locks(&root) {
        said.push_str(&text);
    }
    let canonical = root.canonicalize().unwrap();
    let repo = repo().canonicalize().unwrap();
    for place in [
        root.to_string_lossy().into_owned(),
        canonical.to_string_lossy().into_owned(),
        std::env::temp_dir().to_string_lossy().trim_end_matches('/').to_string(),
        repo.to_string_lossy().into_owned(),
    ] {
        assert!(!said.contains(&place), "'{place}' is in a lock or the output");
    }
    // Every place the output names is a file of the catalogue, by its path
    // inside it.
    for line in out.stdout.lines() {
        if let Some(at) = line.trim().strip_prefix("\"at\": \"")
            && at.contains(".yaml")
        {
            assert!(!at.starts_with('/'), "an absolute place: {line}");
            let file = at.split(".yaml").next().unwrap();
            assert!(root.join(format!("{file}.yaml")).is_file(), "{line} names no file of the catalogue");
        }
    }
}
