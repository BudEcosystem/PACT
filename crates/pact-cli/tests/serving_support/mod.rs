//! Shared helpers for the serving extension's tests (docs/101, docs/102).
//!
//! Each test file uses it with `mod serving_support;`. A clean fixture lives
//! under `tests/trees/`; a refusal is tested by copying it to a fresh folder
//! and changing one line ([`edited`]), then asking `pact check` what it says
//! ([`check`]) and holding the answer to one rule ([`assert_refused`]) or to
//! nothing at all ([`assert_clean`]).
//!
//! [`example`] and [`edited_example`] do the same with the worked catalogue,
//! `examples/serving`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The `pact` binary under test.
pub fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

/// The repository root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fixture tree under `tests/trees/`, by name.
pub fn tree(name: &str) -> PathBuf {
    repo().join("tests/trees").join(name)
}

/// Copy a folder, recursively.
pub fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src)
        .unwrap_or_else(|e| panic!("{}: {e}", src.display()))
        .flatten()
    {
        let (s, d) = (e.path(), dst.join(e.file_name()));
        if s.is_dir() {
            copy_tree(&s, &d);
        } else {
            std::fs::copy(&s, &d).unwrap();
        }
    }
}

/// A fresh, empty folder in the system's temporary folder, named after this
/// process and a counter, so two tests in one run never share one.
pub fn fresh(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dst = std::env::temp_dir().join(format!("pact-serving-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(&dst).unwrap();
    dst
}

/// The fixture `tree`, copied to a fresh folder with one change: the first
/// `from` in `file` (a path inside the tree) becomes `to`. Fails if `from` is
/// not there, so a fixture that drifts is caught here rather than as a test
/// that passes for the wrong reason. Returns the copy's path.
pub fn edited(tree_name: &str, file: &str, from: &str, to: &str) -> String {
    edited_all(tree_name, &[(file, from, to)])
}

/// [`edited`], with several changes, applied in order.
pub fn edited_all(tree_name: &str, changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh(tree_name);
    copy_tree(&tree(tree_name), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(
            text.contains(from),
            "fixture drifted: {from:?} is not in {tree_name}/{file}"
        );
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

/// The worked catalogue, `examples/serving`.
pub fn example() -> PathBuf {
    repo().join("examples/serving")
}

/// The worked catalogue, copied to a fresh folder with changes applied in
/// order, as [`edited_all`] does for a fixture tree.
pub fn edited_example(changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh("example");
    copy_tree(&example(), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(
            text.contains(from),
            "example drifted: {from:?} is not in examples/serving/{file}"
        );
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

/// Re-pin every package a deployment under `path` pins at a digest the
/// package no longer has, to the digest it has now, as an author who meant
/// the change would. A test that edits a package, or moves a deployment to
/// another version, uses it so that the pin is not what it measures.
/// The measurement of `deployment` in the catalogue at `root` as though it
/// had been taken at the revision the deployment now is: an edit moves the
/// `digest` it names (`revision:`), and a figure of another is none.
pub fn remeasured(root: &str, deployment: &str) {
    let r = run_in(None, &["compile", &format!("{root}/deployments/{deployment}")]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let digest = r.json()["digest"].as_str().unwrap().to_string();
    let file = Path::new(root).join(format!("measurements/{deployment}.yaml"));
    let text = std::fs::read_to_string(&file).unwrap();
    let line = text.lines().find(|l| l.starts_with("revision:")).expect("the measurement names its revision").to_string();
    std::fs::write(&file, text.replacen(&line, &format!("revision: \"{digest}\""), 1)).unwrap();
}

pub fn repinned(path: &str) -> String {
    let out = check(path);
    let mut moves: Vec<(String, String)> = Vec::new();
    for line in out.stdout.lines() {
        let (Some(a), Some(b)) = (line.find("at digest '"), line.find("now has digest '")) else {
            continue;
        };
        let old = &line[a + "at digest '".len()..];
        let new = &line[b + "now has digest '".len()..];
        let (Some(o), Some(n)) = (old.find('\''), new.find('\'')) else { continue };
        moves.push((old[..o].to_string(), new[..n].to_string()));
    }
    fn walk(dir: &Path, moves: &[(String, String)]) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, moves);
            } else if p.extension().is_some_and(|x| x == "yaml") {
                let text = std::fs::read_to_string(&p).unwrap();
                let mut changed = text.clone();
                for (old, new) in moves {
                    changed = changed.replace(old.as_str(), new.as_str());
                }
                if changed != text {
                    std::fs::write(&p, changed).unwrap();
                }
            }
        }
    }
    walk(Path::new(path), &moves);
    path.to_string()
}

/// What `pact check` said about one path.
#[derive(Debug)]
pub struct Outcome {
    /// Whether it exited 0.
    pub ok: bool,
    /// Everything it printed on stdout.
    pub stdout: String,
    /// Every diagnostic, as `(severity, rule)` — `("error",
    /// "schema/a-machine-in-the-tree")` — in the order printed.
    pub told: Vec<(String, String)>,
}

impl Outcome {
    /// How many diagnostics carried `rule`, at any severity.
    pub fn count(&self, rule: &str) -> usize {
        self.told.iter().filter(|(_, r)| r == rule).count()
    }

    /// The severity of the first diagnostic carrying `rule`.
    pub fn severity_of(&self, rule: &str) -> Option<&str> {
        self.told
            .iter()
            .find(|(_, r)| r == rule)
            .map(|(s, _)| s.as_str())
    }
}

/// Run `pact check <path>` (with any extra arguments first) and read back what
/// it said.
pub fn check_with(args: &[&str], path: impl AsRef<Path>) -> Outcome {
    let out = pact()
        .arg("check")
        .args(args)
        .arg(path.as_ref())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut told = Vec::new();
    let mut severity = String::new();
    for line in stdout.lines() {
        for s in ["error", "warning", "note"] {
            if line.starts_with(&format!("{s}:")) {
                severity = s.to_string();
            }
        }
        if let Some(rule) = line.trim_start().strip_prefix("rule: ") {
            told.push((severity.clone(), rule.trim().to_string()));
        }
    }
    Outcome {
        ok: out.status.success(),
        stdout,
        told,
    }
}

/// Run `pact check <path>` and read back what it said.
pub fn check(path: impl AsRef<Path>) -> Outcome {
    check_with(&[], path)
}

/// The check failed, and `rule` is among the errors it gave.
pub fn assert_refused(outcome: &Outcome, rule: &str) {
    assert!(
        !outcome.ok,
        "expected a refusal under {rule}, and the check passed:\n{}",
        outcome.stdout
    );
    assert!(
        outcome.told.iter().any(|(s, r)| s == "error" && r == rule),
        "expected an error under {rule}; it said:\n{}",
        outcome.stdout
    );
}

/// The check passed and said nothing at all — no error, no warning, no note.
pub fn assert_clean(outcome: &Outcome) {
    assert!(
        outcome.ok && outcome.told.is_empty(),
        "expected a clean check; it said:\n{}",
        outcome.stdout
    );
}

/// What one run of `pact` said: its exit code, stdout, stderr, and every
/// diagnostic on either, as `(severity, rule)`.
#[derive(Debug)]
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub told: Vec<(String, String)>,
}

impl Run {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    pub fn count(&self, rule: &str) -> usize {
        self.told.iter().filter(|(_, r)| r == rule).count()
    }

    /// stdout, read as JSON.
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("{e}: {}\n{}", self.stdout, self.stderr))
    }
}

fn told_in(text: &str) -> Vec<(String, String)> {
    let mut told = Vec::new();
    let mut severity = String::new();
    for line in text.lines() {
        for s in ["error", "warning", "note"] {
            if line.starts_with(&format!("{s}:")) {
                severity = s.to_string();
            }
        }
        if let Some(rule) = line.trim_start().strip_prefix("rule: ") {
            told.push((severity.clone(), rule.trim().to_string()));
        }
    }
    told
}

/// Run `pact <args>` from `cwd` (the repository when `None`).
pub fn run_in(cwd: Option<&Path>, args: &[&str]) -> Run {
    let mut cmd = pact();
    cmd.args(args);
    cmd.current_dir(cwd.map_or_else(repo, Path::to_path_buf));
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let mut told = told_in(&stdout);
    told.extend(told_in(&stderr));
    Run {
        code: out.status.code().unwrap_or(-1),
        stdout,
        stderr,
        told,
    }
}

/// `pact compile <path>`.
pub fn compile(path: impl AsRef<Path>) -> Run {
    run_in(None, &["compile", &path.as_ref().to_string_lossy()])
}

/// `pact render <path> <args…>` — `&["--target", "t"]`.
pub fn render(path: impl AsRef<Path>, args: &[&str]) -> Run {
    let p = path.as_ref().to_string_lossy().into_owned();
    let mut all = vec!["render", p.as_str()];
    all.extend_from_slice(args);
    run_in(None, &all)
}

/// `pact <args…> --json` from the repository, its stdout read as the one
/// JSON document `--json` promises. Panics, naming stderr, when the run
/// printed anything else.
pub fn run_json(args: &[&str]) -> serde_json::Value {
    let mut all: Vec<&str> = args.to_vec();
    if !all.contains(&"--json") {
        all.push("--json");
    }
    run_in(None, &all).json()
}

/// `pact <command> <path> <args…>` from the repository — the runners of
/// phases 5-6 share it.
fn command(command: &str, path: impl AsRef<Path>, args: &[&str]) -> Run {
    let p = path.as_ref().to_string_lossy().into_owned();
    let mut all = vec![command, p.as_str()];
    all.extend_from_slice(args);
    run_in(None, &all)
}

/// `pact ir <deployment> <args…>` (phases 5-6, S1).
pub fn ir(path: impl AsRef<Path>, args: &[&str]) -> Run {
    command("ir", path, args)
}

/// `pact propose <deployment> <args…>` (phases 5-6, S4).
pub fn propose(path: impl AsRef<Path>, args: &[&str]) -> Run {
    command("propose", path, args)
}

/// `pact plan <catalogue> <args…>` (phases 5-6, S5).
pub fn plan(path: impl AsRef<Path>, args: &[&str]) -> Run {
    command("plan", path, args)
}
