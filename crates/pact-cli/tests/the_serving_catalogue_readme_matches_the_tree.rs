//! **The serving catalogue's README matches its tree** (the house style of
//! `the_worked_example_readme_matches_the_tree.rs`, for `examples/serving`).
//!
//! `examples/serving/README.md` is the map a host's operator reads to learn
//! what a serving catalogue holds: what each folder is, which deployment is
//! which family, and which package is which. `pact check` reads the tree and
//! never reads the README, so prose about the tree can drift in both
//! directions and nothing notices:
//! - a row naming a path that is not there sends the reader nowhere;
//! - a file with no row is a part of the catalogue nobody is shown;
//! - a deployment the README never names is a family or an example a reader
//!   never learns exists.
//!
//! All three are held here, and the README's promise that every figure is
//! illustrative is held to its exact words.
//!
//! The hole, measured before: the catalogue and its README were written
//! together and nothing held them together afterwards.
//!
//! Mutation, measured: add a file the table has no row for
//! ([`a_file_with_no_row_is_caught`] does it in a copy), or rename a
//! deployment folder (its row's path then names nothing, and the deployment's
//! new name is in no row).

use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn root() -> PathBuf {
    repo().join("examples/serving")
}

fn readme_of(root: &Path) -> String {
    let p = root.join("README.md");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Every file of the catalogue, relative to its root.
fn files_of(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    assert!(out.len() > 30, "only {} files found — the walk is wrong, not the tree", out.len());
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            out.push(path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
}

fn backticked(text: &str) -> Vec<String> {
    text.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// The backticked spans in the left-hand cell of each row of the table under
/// `## What each file is for`.
fn table_patterns(readme: &str) -> Vec<String> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in readme.lines() {
        if line.starts_with("## What each file is for") {
            inside = true;
            continue;
        }
        if inside && line.starts_with("## ") {
            break;
        }
        if !inside || !line.starts_with('|') {
            continue;
        }
        if let Some(cell) = line.split('|').nth(1) {
            out.extend(backticked(cell));
        }
    }
    // A guard on the parser only, deliberately low: it must never be the
    // assertion that fires when the table is merely incomplete.
    assert!(out.len() >= 5, "only {} paths parsed out of the table — the parser is broken", out.len());
    out
}

/// `packages/aggregated/` is everything under a folder; anything else is one
/// exact file.
fn describes(pattern: &str, path: &str) -> bool {
    match pattern.strip_suffix('/') {
        Some(dir) => path.starts_with(&format!("{dir}/")),
        None => pattern == path,
    }
}

fn unmapped(root: &Path) -> Vec<String> {
    let patterns = table_patterns(&readme_of(root));
    files_of(root)
        .into_iter()
        .filter(|f| f != "README.md" && !patterns.iter().any(|p| describes(p, f)))
        .collect()
}

#[test]
fn every_path_the_table_names_is_really_there() {
    let files = files_of(&root());
    let dead: Vec<String> = table_patterns(&readme_of(&root()))
        .into_iter()
        .filter(|p| !files.iter().any(|f| describes(p, f)))
        .collect();
    assert!(
        dead.is_empty(),
        "examples/serving/README.md names {} path(s) that are not in the tree: {dead:?}\n  \
         fix: name a path that exists, or delete the row",
        dead.len()
    );
}

#[test]
fn every_file_in_the_catalogue_is_named_by_a_row() {
    let missing = unmapped(&root());
    assert!(
        missing.is_empty(),
        "examples/serving/README.md has no row for {} file(s): {missing:?}\n  \
         fix: add a row  | `<path>` | one plain sentence saying what it says |",
        missing.len()
    );
}

#[test]
fn every_deployment_is_named_in_the_readme() {
    let readme = readme_of(&root());
    let mut absent = Vec::new();
    for entry in std::fs::read_dir(root().join("deployments")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !readme.contains(&format!("`{name}`")) && !readme.contains(&format!("deployments/{name}/")) {
            absent.push(name);
        }
    }
    assert!(absent.is_empty(), "the README never names the deployment(s) {absent:?}");
}

#[test]
fn every_path_the_prose_names_is_really_there() {
    // Fenced blocks are commands run from the repository root; table rows are
    // held above; a span holding `<` is a pattern (`packages/<name>/…`), not a
    // path.
    let files = files_of(&root());
    let mut fenced = false;
    let mut dead = Vec::new();
    for (n, line) in readme_of(&root()).lines().enumerate() {
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || line.starts_with('|') {
            continue;
        }
        for span in backticked(line) {
            if !span.contains('/') || span.contains('<') || span.contains(' ') {
                continue;
            }
            let want = span.trim_end_matches('/');
            let there = files.iter().any(|f| {
                f == want || f.starts_with(&format!("{want}/")) || f.contains(&format!("/{want}/")) || f.ends_with(&format!("/{want}"))
            });
            if !there {
                dead.push(format!("line {}: `{span}`", n + 1));
            }
        }
    }
    assert!(dead.is_empty(), "examples/serving/README.md points at paths not in the tree: {dead:?}");
}

#[test]
fn the_readme_says_every_figure_is_illustrative_and_how_to_check_it() {
    let readme = readme_of(&root());
    assert!(readme.contains("Every figure in this folder is illustrative"));
    assert!(readme.contains("pact check examples/serving"));
}

#[test]
fn a_file_with_no_row_is_caught() {
    let copy = std::env::temp_dir().join(format!("pact-serving-readme-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&copy);
    copy_tree(&root(), &copy);
    std::fs::write(copy.join("records/scorers/random.yaml"), "description: Picks a member at random.\n").unwrap();
    assert_eq!(unmapped(&copy), vec!["records/scorers/random.yaml".to_string()]);
    let _ = std::fs::remove_dir_all(&copy);
}

fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let (s, d) = (e.path(), dst.join(e.file_name()));
        if s.is_dir() {
            copy_tree(&s, &d);
        } else {
            std::fs::copy(&s, &d).unwrap();
        }
    }
}
