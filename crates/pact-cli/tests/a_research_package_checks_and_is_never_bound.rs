//! **A research package checks, and is never bound** (docs/101 §4.8,
//! docs/102 §5.1, §5.4 (2), §14 row 6, acceptance test 40).
//!
//! `status: research` marks an arrangement only a paper describes. Its
//! package is held to every rule a released one is — its fixture merges,
//! fills its places and keeps its relations — and a catalogue row served by
//! a deployment that uses it is reported, as a note, as one no agent's call
//! reaches (`serving/a-research-deployment-is-never-bound`, said by the rows
//! check). A note fails nothing: the catalogue loads.
//!
//! Phase 6 (plan D8): what a research package `requires:` and no engine lists
//! is what it waits for — a note, `serving/a-research-package-waits-for-a-token`,
//! never `serving/an-engine-that-cannot` — and its gate **lifts** once every
//! such token is listed at `stable` or `plugin` exposure by the pool's engine
//! or a plugin installed into it: the row is then bound like any other, and
//! the package's `status:` stays `research`. A token listed only behind a
//! developer flag lifts nothing.
//!
//! The fixture's package requires `unit-members.layer-relay`, which no engine
//! of the tree lists (requests-to-integration S7-R1 writes it into
//! `tests/trees/serving-research-package`; until it is applied, [`fixture`]
//! lays it over a copy). Under D8 a research package whose every token is
//! listed already is bindable, so the token is what keeps this fixture a
//! research arrangement nobody runs.
//!
//! The hole, measured before: `status:` was read by nothing, so a row served
//! by a research arrangement looked bindable.
//!
//! Mutations, measured: write `status: released` on the package (bind it
//! with no engine that runs it) and `a_row_served_by_it_is_noted_as_never_bound`
//! fails — nothing is said. Lift the gate on any listing, whatever its
//! exposure, and `a_token_behind_a_developer_flag_lifts_nothing` fails; keep
//! the gate shut whatever is listed and `a_plugin_that_lists_the_token_lifts_the_gate`
//! fails; say an unmet token of a research package as `an-engine-that-cannot`
//! and `the_package_and_its_fixture_check_like_any_other` fails (the check
//! exits 1).

mod serving_support;

use std::path::PathBuf;

use serving_support::{assert_refused, check, check_with, edited_all, repinned, tree};

const TREE: &str = "serving-research-package";
const NOTE: &str = "serving/a-research-deployment-is-never-bound";
const WAITS: &str = "serving/a-research-package-waits-for-a-token";
const PACKAGE: &str = "packages/layer-split/1/package.yaml";
const REQUIRES: &str = "requires: {servers: [parallel-axes.tp]}";
const WAITING: &str = "requires: {servers: [parallel-axes.tp, unit-members.layer-relay]}";

/// The fixture tree, with the token its package waits for (S7-R1): the tree
/// itself once the request is applied, else a copy with it laid in and the
/// deployment re-pinned.
fn fixture() -> PathBuf {
    let text = std::fs::read_to_string(tree(TREE).join(PACKAGE)).unwrap();
    if text.contains(WAITING) {
        return tree(TREE);
    }
    PathBuf::from(repinned(&edited_all(TREE, &[(PACKAGE, REQUIRES, WAITING)])))
}

/// `fixture()` with more edits, re-pinned.
fn fixture_with(changes: &[(&str, &str, &str)]) -> String {
    let base = fixture();
    let dst = serving_support::fresh("research-package");
    serving_support::copy_tree(&base, &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    repinned(&dst.to_string_lossy())
}

/// A plugin installed into the tree's engine that lists the member kind at
/// `exposure`.
fn plugin(exposure: &str) -> String {
    format!(
        "description: A plugin that relays a layer's work between the devices of one unit.\nbuild: {{version: \"0.1\"}}\n\
         versions:\n  - {{engine: token-engine, range: \">=1.0\"}}\ntokens:\n  unit-members:\n    layer-relay:\n      \
         source: \"unverified: the plugin's readme (illustrative)\"\n      exposure: {exposure}\n      cadence: layer\n"
    )
}

fn with_plugin(exposure: &str) -> String {
    let path = fixture_with(&[]);
    let dir = PathBuf::from(&path).join("records/engine-plugins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("layer-relay.yaml"), plugin(exposure)).unwrap();
    path
}

#[test]
fn the_package_and_its_fixture_check_like_any_other() {
    let out = check_with(&["--deny-warnings"], fixture());
    assert!(out.ok, "{}", out.stdout);
    let others: Vec<_> = out.told.iter().filter(|(_, r)| r != NOTE && r != WAITS).collect();
    assert!(others.is_empty(), "{}", out.stdout);
    // What it waits for is said once, on the deployment that uses it (never
    // on the package's own fixture), as a note.
    assert_eq!(out.count(WAITS), 1, "{}", out.stdout);
    assert_eq!(out.severity_of(WAITS), Some("note"));
    assert!(out.stdout.contains("'unit-members.layer-relay'"), "{}", out.stdout);
}

#[test]
fn a_row_served_by_it_is_noted_as_never_bound() {
    let out = check(fixture());
    assert_eq!(out.count(NOTE), 1, "{}", out.stdout);
    assert_eq!(out.severity_of(NOTE), Some("note"));
    assert!(out.stdout.contains("'layer-split@1'"), "{}", out.stdout);
}

#[test]
fn a_released_package_is_not_noted() {
    let copy = fixture_with(&[(PACKAGE, "status: research", "status: released")]);
    let out = check(&copy);
    assert_eq!(out.count(NOTE), 0);
    // Released, the missing token is a refusal again: nothing waits.
    assert_eq!(out.count(WAITS), 0);
    assert_refused(&out, "serving/an-engine-that-cannot");
}

#[test]
fn a_research_package_is_still_held_to_its_relations() {
    let copy = fixture_with(&[(PACKAGE, "runs-on: {keep-together: {level: node", "runs-on: {keep-together: {level: rack")]);
    assert_refused(&check(&copy), "serving/a-must-hold-atom-failed");
}

/// The gate lifts: a plugin installed into the pool's engine lists the token
/// at `plugin` exposure, and the row is no longer noted — while the package
/// still says `status: research`.
#[test]
fn a_plugin_that_lists_the_token_lifts_the_gate() {
    let path = with_plugin("plugin");
    let out = check_with(&["--deny-warnings"], &path);
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.count(NOTE), 0, "{}", out.stdout);
    assert_eq!(out.count(WAITS), 0, "{}", out.stdout);
    let package = std::fs::read_to_string(PathBuf::from(&path).join(PACKAGE)).unwrap();
    assert!(package.contains("status: research"), "the published version never changes");
}

#[test]
fn a_token_behind_a_developer_flag_lifts_nothing() {
    for exposure in ["dev-flag", "internal-hook"] {
        let out = check(with_plugin(exposure));
        assert_eq!(out.count(NOTE), 1, "{exposure}: {}", out.stdout);
        assert!(out.stdout.contains("listed only at exposure"), "{exposure}: {}", out.stdout);
    }
}
