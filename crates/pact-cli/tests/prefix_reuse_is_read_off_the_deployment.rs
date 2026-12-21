//! Doc 101 test 14 (docs/101 §5.2): prefix reuse is read off the
//! deployment — `guaranteed`, `opportunistic` or `none` — never taken from a
//! measurement's word for it. `guaranteed` needs a kept cache of the
//! engine's state found by the request's start, a scorer that `keeps:` it
//! (the affinity is read from the chooser, never from a scorer's name), and
//! `forgets.after` no sooner than the p95 gap between turns; and it holds
//! only within one `kept-apart-by` partition, which the reason says.
//!
//! Mutation, measured: reading `guaranteed` without the chooser's `keeps:`
//! (the chooser check removed from `exposure::prefix_reuse`) fails
//! `without_the_affinity_chooser_it_is_only_opportunistic` and
//! `a_measurement_may_not_claim_more_than_the_deployment_bears_out`.

mod serving_support;

use std::path::Path;

use camino::Utf8Path;
use pact_control::figures::PrefixReuse;
use pact_control::figures::reuse::prefix_reuse;
use serving_support::*;

fn schema() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    pact_schema::from_doc::schema_from_yaml(&text, &mut d)
}

/// What deployment `name` of the catalogue at `root` is built for.
fn reuse(root: &str, name: &str) -> (PrefixReuse, String) {
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(Utf8Path::new(root), &schema(), &models);
    let cat = c.catalogue();
    let m = pact_loader::serving::resolve::merged(&cat)
        .into_iter()
        .find(|m| !m.is_fixture && m.name == name)
        .unwrap();
    let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap();
    prefix_reuse(&rd)
}

fn rows_tree(changes: &[(&str, &str, &str)]) -> String {
    edited_all("serving-rows", changes)
}

const CHAT_PD: &str = "deployments/chat-pd/deployment.yaml";

#[test]
fn a_cache_found_by_the_start_chosen_by_and_outlasting_the_gap_is_guaranteed() {
    let (word, why) = reuse(&rows_tree(&[]), "chat-pd");
    assert_eq!(word, PrefixReuse::Guaranteed, "{why}");
    assert!(why.contains("session-affinity"), "the chooser is named: {why}");
    assert!(why.contains("only within one tenant"), "the partition is said: {why}");
}

#[test]
fn without_the_affinity_chooser_it_is_only_opportunistic() {
    let tree = rows_tree(&[(CHAT_PD, "{scorer: session-affinity, keeps: conversations, weight: 4}", "{scorer: session-affinity, weight: 4}")]);
    let (word, why) = reuse(&tree, "chat-pd");
    assert_eq!(word, PrefixReuse::Opportunistic, "{why}");
    assert!(why.contains("no scorer of the route chooses a member by it"), "{why}");
}

#[test]
fn a_cache_that_forgets_before_the_next_turn_is_only_opportunistic() {
    let tree = rows_tree(&[(CHAT_PD, "forgets: {by: lease, after: 60s}", "forgets: {by: lease, after: 30s}")]);
    let (word, why) = reuse(&tree, "chat-pd");
    assert_eq!(word, PrefixReuse::Opportunistic, "{why}");
    assert!(why.contains("sooner than the p95 gap between turns (41s)"), "{why}");
}

#[test]
fn no_kept_cache_is_none() {
    let (word, _) = reuse(&rows_tree(&[]), "chat-one");
    assert_eq!(word, PrefixReuse::None);
}

/// The check holds a measurement's `guaranteed` to the deployment.
#[test]
fn a_measurement_may_not_claim_more_than_the_deployment_bears_out() {
    let measured = "provenance:\n  source: a run (illustrative)\n  harness: a closed-loop run (illustrative)\n  sample-size: 200\nprefix-reuse: guaranteed\n";
    let claim = (
        "measurements/chat-pd.yaml",
        "provenance:\n  source: not measured yet\nprefix-reuse: none\n",
        measured,
    );
    assert_clean(&check(rows_tree(&[claim])));
    let without = rows_tree(&[claim, (CHAT_PD, "{scorer: session-affinity, keeps: conversations, weight: 4}", "{scorer: session-affinity, weight: 4}")]);
    let out = check(&without);
    assert_refused(&out, "serving/a-prefix-reuse-the-deployment-does-not-bear-out");
    assert!(out.stdout.contains("measurements/chat-pd.yaml"), "{}", out.stdout);
    assert!(Path::new(&without).join(CHAT_PD).is_file());
}
