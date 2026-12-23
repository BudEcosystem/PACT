//! **`exact` needs evidence** (docs/102 §4.4, acceptance 10).
//!
//! A work is `exact` only when the work-kind token of every engine on its path
//! lists `exact-by:` (`batch-invariant` or `bitwise-verified`). Without it the
//! best is `exact-up-to-numerics`. A record that claims `at-best: exact` with
//! no `exact-by:`, or gives `exact-by:` with `source: unknown`, is a claim
//! nobody backed: the work is `unverified`, treated as `approximate`. A token's
//! `at-best:` caps the class: a draft's best is `verified`, and so is every
//! answer that returns through it. A written `answers:` above the derived
//! class is `serving/approximate-answers-unmarked`.
//!
//! The hole, measured before: `answers: exact` was taken at its word; a
//! record's self-declared `at-best: exact` with nothing behind it was enough.
//!
//! Mutation, measured: trust a plugin's (or any record's) self-declared
//! `exact` — treat `at-best: exact` as evidence in `Walk::work_kind` — and
//! `a_record_that_claims_exact_with_no_evidence_is_unverified` and
//! `a_plugins_self_declared_exact_is_not_trusted` fail, each checking clean.
//! Take `exact` as the base whatever `exact-by:` says and those two and
//! `exact_with_no_evidence_is_up_to_numerics_at_best` fail. Drop the
//! `at-best:` cap and `a_draft_is_verified_at_best` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all, tree};

const TREE: &str = "serving-answers";
const ENGINE: &str = "engines/token-engine.yaml";
const UNMARKED: &str = "serving/approximate-answers-unmarked";

const WRITE_EVIDENCE: &str = "    streams: tokens\n    exact-by: bitwise-verified\n";

/// With evidence for both work kinds, `exact` stands.
#[test]
fn exact_with_evidence_is_clean() {
    assert_clean(&check(tree(TREE)));
}

/// One edit: the writing work kind loses its `exact-by:`.
#[test]
fn exact_with_no_evidence_is_up_to_numerics_at_best() {
    let said = check(edited(
        TREE,
        ENGINE,
        WRITE_EVIDENCE,
        "    streams: tokens\n",
    ));
    assert_refused(&said, UNMARKED);
    assert!(
        said.stdout
            .contains("`write-output` in the deployment `exact-one`"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("`exact-up-to-numerics` at best"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("gives no `exact-by:` evidence"),
        "{}",
        said.stdout
    );
}

/// One edit: the record claims `at-best: exact` in place of evidence.
#[test]
fn a_record_that_claims_exact_with_no_evidence_is_unverified() {
    let said = check(edited(
        TREE,
        ENGINE,
        WRITE_EVIDENCE,
        "    streams: tokens\n    at-best: exact\n",
    ));
    assert_refused(&said, UNMARKED);
    assert!(
        said.stdout.contains("`unverified` at best"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("a claim nobody backed"),
        "{}",
        said.stdout
    );
}

/// One edit: the evidence is there and nobody can say where it came from.
#[test]
fn evidence_from_an_unknown_source_is_unverified() {
    let said = check(edited(
        TREE,
        ENGINE,
        "  write-output:\n    source: the engine's manual, serving modes\n",
        "  write-output:\n    source: unknown\n",
    ));
    assert_refused(&said, UNMARKED);
    assert!(said.stdout.contains("`source: unknown`"), "{}", said.stdout);
}

/// One edit: the deployment `exact-one` asks for a work kind only a plugin
/// lists, and the plugin claims `at-best: exact` with no `exact-by:`. Whether
/// the plugin is found (it then backs nothing) or not (the engine then lists
/// nothing), the claim is refused.
#[test]
fn a_plugins_self_declared_exact_is_not_trusted() {
    let root = edited(
        TREE,
        "deployments/exact-one/deployment.yaml",
        "write-output: {kind: write-output,",
        "write-output: {kind: write-fast,",
    );
    let plugins = std::path::Path::new(&root).join("records/engine-plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(
        plugins.join("fast-writer.yaml"),
        "description: A plugin that writes faster and says its answers are exact.\n\
         versions:\n  - {engine: token-engine, range: \">=1.0\"}\n\
         tokens:\n  work-kinds:\n    write-fast:\n      source: the plugin's own notes\n      \
         counted-in: tokens\n      streams: tokens\n      at-best: exact\n",
    )
    .unwrap();
    let said = check(&root);
    assert_refused(&said, UNMARKED);
    assert!(
        said.stdout
            .contains("`write-output` in the deployment `exact-one`"),
        "{}",
        said.stdout
    );
}

/// One edit: the drafting deployment claims `exact` for the work its draft
/// returns through.
#[test]
fn a_draft_is_verified_at_best() {
    let said = check(edited(
        TREE,
        "deployments/drafting/deployment.yaml",
        "answers: verified}",
        "answers: exact}",
    ));
    assert_refused(&said, UNMARKED);
    assert!(
        said.stdout.contains("`verified` at best"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("`at-best: verified`"),
        "{}",
        said.stdout
    );
}

/// Claiming less than the evidence allows is never refused.
#[test]
fn claiming_less_than_the_evidence_allows_is_clean() {
    let said = check(edited(
        TREE,
        "deployments/exact-one/deployment.yaml",
        "hands-on-every: step, answers: exact}",
        "hands-on-every: step, answers: exact-up-to-numerics}",
    ));
    assert_clean(&said);
}

/// A baseline record decides nothing: the missing evidence is reported as a
/// note under the same rule, and nothing is refused on it.
#[test]
fn a_baseline_record_reports_missing_evidence_and_refuses_nothing() {
    let said = check(edited_all(
        TREE,
        &[
            (ENGINE, "record-basis: exact", "record-basis: baseline"),
            (ENGINE, WRITE_EVIDENCE, "    streams: tokens\n"),
        ],
    ));
    assert!(
        !said.told.iter().any(|(s, r)| s == "error" && r == UNMARKED),
        "{}",
        said.stdout
    );
    assert_eq!(said.severity_of(UNMARKED), Some("note"), "{}", said.stdout);
}
