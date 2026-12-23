//! **A rewrite's fixtures hold before and after** (docs/102 §7.5 "fixtures:
//! before and after graphs"; plan §4.3).
//!
//! For each `fixtures:` pair of a rewrite, `pact_ir::rewrite::fixtures`
//! holds three things: the IR of `before` gives exactly one candidate of the
//! rewrite (its measured conditions taken to hold: a fixture fixes the shape,
//! not the load); the catalogue with that candidate's patch laid over it
//! checks clean; and the IR of the patched `before` equals the IR of `after`,
//! node for node and hyperedge for hyperedge, modulo the deployment's name.
//!
//! The fixtures are in `tests/trees/serving-rewrites`: decode-to-wide-ep
//! takes `moe-narrow` to `moe-wide`, capture-graphs takes the worked
//! `chat-b-pd` to `chat-b-graphs`. The tree's two records are the worked
//! catalogue's, with the `fixtures:` lines added, and a test holds them so.
//!
//! These read the IR the builder makes (S1's `lower`, with S2's costs and
//! S7's compute levels): they hold the rewrite and the builder together.

mod serving_support;

use camino::Utf8PathBuf;
use pact_ir::rewrite::{FixtureVerdict, fixtures};
use serving_support::{copy_tree, example, fresh, repo, tree};

fn spec() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    pact_schema::from_doc::schema_from_yaml(&text, &mut d)
}

fn models() -> String {
    std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap()
}

/// The fixture tree over a copy of the worked catalogue, with `(file, from,
/// to)` edits applied.
fn verdicts(edits: &[(&str, &str, &str)]) -> Vec<FixtureVerdict> {
    let dst = fresh("rewrite-fixtures");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-rewrites"), &dst);
    for (file, from, to) in edits {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "the fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    let root = Utf8PathBuf::from_path_buf(dst).unwrap();
    let (schema, models) = (spec(), models());
    let c = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    fixtures(&c, &schema, &models)
}

/// The tree's records are the worked ones with only `fixtures:` added.
///
/// Mutation, measured: changing one condition of the tree's copy (not the
/// worked record) fails this test.
#[test]
fn the_tree_records_are_the_worked_records_with_their_fixtures() {
    for name in ["decode-to-wide-ep", "capture-graphs"] {
        let worked = std::fs::read_to_string(example().join(format!("rewrites/{name}.yaml"))).unwrap();
        let tree_copy = std::fs::read_to_string(tree("serving-rewrites").join(format!("rewrites/{name}.yaml"))).unwrap();
        let added = tree_copy.strip_prefix(worked.as_str()).unwrap_or_else(|| panic!("{name}: the tree's copy is not the worked record and more"));
        let lines: Vec<&str> = added.lines().filter(|l| !l.trim_start().starts_with('#')).collect();
        assert_eq!(lines.first().copied(), Some("fixtures:"), "{name}: {added}");
        assert!(lines[1..].iter().all(|l| l.trim_start().starts_with("- {before: ")), "{name}: {added}");
    }
}

/// Both fixtures hold.
///
/// Mutation, measured: see `a_fixture_whose_after_differs_does_not_hold`;
/// and leaving a figure's source (`deployments/<d>: …`) with its
/// deployment's name in what is compared fails this test (every pool and
/// keep node differs by its name alone).
#[test]
fn every_fixture_holds() {
    let v = verdicts(&[]);
    let pairs: Vec<(&str, &str, &str)> = v.iter().map(|x| (x.rewrite.as_str(), x.before.as_str(), x.after.as_str())).collect();
    assert_eq!(pairs, [("capture-graphs", "chat-b-pd", "chat-b-graphs"), ("decode-to-wide-ep", "moe-narrow", "moe-wide")]);
    for x in &v {
        assert!(x.holds, "{:#}", x.to_json());
        assert_eq!(x.candidates.len(), 1);
        assert_eq!(x.assumed.len(), 1, "each worked rewrite reads one measured value");
    }
}

/// An `after` that is not what the patch makes does not hold, and says which
/// node differs; a `before` the rewrite does not match gives no candidate.
///
/// Mutation, measured: comparing nodes by id only (not content) passes the
/// changed `after` and fails this test.
#[test]
fn a_fixture_whose_after_differs_does_not_hold() {
    let v = verdicts(&[("deployments/chat-b-graphs/deployment.yaml", "compile.graphs: piecewise", "compile.graphs: full")]);
    let graphs = v.iter().find(|x| x.rewrite == "capture-graphs").unwrap();
    assert_eq!(graphs.candidates.len(), 1, "{:#}", graphs.to_json());
    assert!(!graphs.holds, "{:#}", graphs.to_json());
    assert!(graphs.differences.iter().any(|d| d.contains("#pool/writers")), "{:#}", graphs.to_json());
    let v = verdicts(&[("rewrites/capture-graphs.yaml", "{before: chat-b-pd,", "{before: moe-narrow,")]);
    let graphs = v.iter().find(|x| x.rewrite == "capture-graphs").unwrap();
    assert!(graphs.candidates.is_empty() && !graphs.holds, "{:#}", graphs.to_json());
}
