//! docs/102 §15 test 1, the no-code line of §3.1: a catalogue whose engine,
//! engine plugin, scorer, store, transport, site profile, packages, pools
//! and operator pool all have names minted while this test runs — names no
//! binary under test could have known when it was built — checks, compiles,
//! renders on two targets, walks and publishes exactly as the catalogue it
//! was copied from does, under the renaming.
//!
//! `tests/trees/serving-fresh` writes every such name as `fx-<word>`. The
//! test copies it twice, and in one copy replaces every `fx-<word>` — in
//! every file and every file or folder name, the packages included — with
//! `fresh-<pid>-<n>-<word>`, `n` counted from 10 in the order of the old
//! names so the new ones sort as the old did; the deployments pin their
//! packages' new digests (a renamed package is a new package). Then each
//! command's output on the renamed copy equals its output on the other copy
//! with the same renaming applied, once digests (which hash the names) are
//! set aside and lists compared without their order.
//!
//! The render targets and the substrate keep their names: a target is found
//! by its record's `renderer:`, and its record — data, which names the
//! engines it spells — is renamed with everything else.
//!
//! Mutation, measured: a branch on a name in a component — `if
//! pool.engine.name.starts_with("fx-")` publishing `tool-calling: parallel`
//! in `figures::publish` — fails `the_renamed_catalogue_does_what_the_original_does`
//! on `publish`. The engine-name guard (`no_checker_branches_on_an_engine_name`)
//! is the static half: it reads the source for names; this is the half that
//! runs the binary on names it cannot have read.

mod serving_support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use serving_support::*;

/// Every deployment of the fixture, with the two targets it is rendered on.
const RENDERS: &[(&str, [&str; 2])] = &[("chat-one", ["lws", "kserve"]), ("chat-split", ["dynamo", "lws"])];

/// The `fx-<word>` names written anywhere in `text`, each a maximal run of
/// lower-case letters, digits and dashes starting `fx-`.
fn names_in(text: &str, into: &mut std::collections::BTreeSet<String>) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while let Some(at) = text[i..].find("fx-") {
        let start = i + at;
        let before = start.checked_sub(1).map(|b| bytes[b]);
        let boundary = before.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'-'));
        let mut end = start + 3;
        while end < bytes.len() && (bytes[end].is_ascii_lowercase() || bytes[end].is_ascii_digit() || bytes[end] == b'-') {
            end += 1;
        }
        if boundary && end > start + 3 {
            into.insert(text[start..end].trim_end_matches('-').to_string());
        }
        i = end.max(start + 3);
    }
}

/// `text` with every name of `map` replaced: the longest name that starts
/// at a boundary (not after a letter or digit) and ends at one (not before a
/// letter or digit) — so a name a target joins into its own, as in
/// `chat-split-fx-pool-readers-gpu-80g`, is renamed inside it too.
fn renamed(text: &str, map: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary && text[i..].starts_with("fx-") {
            let found = map
                .iter()
                .filter(|(old, _)| {
                    text[i..].starts_with(old.as_str())
                        && bytes.get(i + old.len()).is_none_or(|b| !b.is_ascii_alphanumeric())
                })
                .max_by_key(|(old, _)| old.len());
            if let Some((old, new)) = found {
                out.push_str(new);
                i += old.len();
                continue;
            }
        }
        let c = text[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Every `fx-` name of the fixture, mapped to a name minted now.
fn minted(dir: &Path) -> BTreeMap<String, String> {
    let mut names = std::collections::BTreeSet::new();
    let mut all = Vec::new();
    files(dir, &mut all);
    for f in &all {
        names_in(&std::fs::read_to_string(f).unwrap(), &mut names);
        names_in(&f.strip_prefix(dir).unwrap().to_string_lossy(), &mut names);
    }
    let pid = std::process::id();
    names
        .into_iter()
        .enumerate()
        .map(|(n, old)| {
            let word = old.trim_start_matches("fx-").to_string();
            (old, format!("fresh-{pid}-{}-{word}", n + 10))
        })
        .collect()
}

/// A copy of the fixture with every name in `map` replaced, in files and in
/// the names of files and folders, its packages re-pinned.
fn renamed_copy(src: &Path, map: &BTreeMap<String, String>) -> String {
    let dst = fresh("fresh-renamed");
    let mut all = Vec::new();
    files(src, &mut all);
    for f in &all {
        let rel = renamed(&f.strip_prefix(src).unwrap().to_string_lossy(), map);
        let to = dst.join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, renamed(&std::fs::read_to_string(f).unwrap(), map)).unwrap();
    }
    repinned(&dst.to_string_lossy())
}

/// `text` as the original's output reads once renamed: digests and the
/// folder each copy lives in set aside.
fn normal(text: &str, root: &str) -> String {
    let text = text.replace(root, "<root>");
    let mut out = String::new();
    let mut hex = String::new();
    let flush = |hex: &mut String, out: &mut String| {
        if hex.len() >= 12 {
            out.push_str("<hex>");
        } else {
            out.push_str(hex);
        }
        hex.clear();
    };
    for c in text.chars() {
        if c.is_ascii_hexdigit() && !c.is_ascii_uppercase() {
            hex.push(c);
        } else {
            flush(&mut hex, &mut out);
            out.push(c);
        }
    }
    flush(&mut hex, &mut out);
    out
}

/// A JSON document with every list sorted, so two outputs compare without
/// the order names sort in.
fn unordered(v: Value) -> Value {
    match v {
        Value::Array(items) => {
            let mut items: Vec<Value> = items.into_iter().map(unordered).collect();
            items.sort_by_key(|x| x.to_string());
            Value::Array(items)
        }
        Value::Object(m) => {
            let sorted: BTreeMap<String, Value> = m.into_iter().map(|(k, x)| (k, unordered(x))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        other => other,
    }
}

/// What every command said on the catalogue at `root`, by command, as
/// normal text: each JSON document read and its lists sorted.
fn outputs(root: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let check = run_in(None, &["check", "--deny-warnings", root]);
    assert_eq!(check.code, 0, "pact check --deny-warnings {root}:\n{}{}", check.stdout, check.stderr);
    assert!(check.told.is_empty(), "{}", check.stdout);
    for (deployment, targets) in RENDERS {
        let path = format!("{root}/deployments/{deployment}");
        let mut runs: Vec<(String, Vec<String>)> = vec![("compile".into(), vec!["compile".into(), path.clone()])];
        for t in targets {
            runs.push((format!("render {t}"), vec!["render".into(), path.clone(), "--target".into(), (*t).to_string()]));
        }
        runs.push(("walk".into(), vec!["walk".into(), path.clone(), "--json".into()]));
        runs.push(("publish".into(), vec!["publish".into(), path.clone(), "--json".into()]));
        for (what, args) in runs {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let r = run_in(None, &args);
            assert_eq!(r.code, 0, "pact {}:\n{}", args.join(" "), r.stderr);
            out.insert(format!("{deployment}: {what}"), normal(&unordered(r.json()).to_string(), root));
        }
    }
    out
}

#[test]
fn the_renamed_catalogue_does_what_the_original_does() {
    let original = fresh("fresh-original");
    copy_tree(&tree("serving-fresh"), &original);
    let map = minted(&original);
    for kind in ["engine", "plugin", "scorer", "store", "link", "profile", "together", "split", "pool-together", "pool-readers", "pool-writers", "pool-scorers"] {
        assert!(map.contains_key(&format!("fx-{kind}")), "the fixture names fx-{kind}: {map:?}");
    }
    let fresh_root = renamed_copy(&original, &map);
    let mut leftover = std::collections::BTreeSet::new();
    let mut all = Vec::new();
    files(Path::new(&fresh_root), &mut all);
    for f in &all {
        names_in(&std::fs::read_to_string(f).unwrap(), &mut leftover);
    }
    assert!(leftover.is_empty(), "every old name is gone: {leftover:?}");

    let root = original.to_string_lossy().into_owned();
    let before: BTreeMap<String, String> = outputs(&root)
        .into_iter()
        .map(|(k, v)| (k, renamed(&v, &map)))
        .map(|(k, v)| {
            // A renamed text sorts again: read it back and sort its lists.
            let v = serde_json::from_str::<Value>(&v).map(|j| unordered(j).to_string()).unwrap_or(v);
            (k, v)
        })
        .collect();
    // A revision is a digest, and names are in what it is taken over.
    for e in std::fs::read_dir(Path::new(&fresh_root).join("measurements")).unwrap().flatten() {
        remeasured(&fresh_root, e.path().file_stem().unwrap().to_str().unwrap());
    }
    let after = outputs(&fresh_root);
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    for (what, b) in &before {
        assert_eq!(b, &after[what], "{what} differs under the renaming");
    }
    assert!(before.keys().any(|k| k.ends_with("publish")) && before.keys().any(|k| k.contains("render")));
}

/// The fixture is a catalogue of its own and checks clean.
#[test]
fn the_fixture_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree("serving-fresh")));
}
