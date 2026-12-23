//! Docs/101 §12 test 3 (rule 2, `serving/an-engine-that-cannot`): every open
//! name a deployment writes is held against the record of the engine that has
//! to understand it, at check time, and refused on the line that wrote it.
//!
//! The hole: before these checks the serving checks held no name of a deployment
//! against any engine record — a work kind, a way of splitting, a payload, a
//! transport, a number format, a reader or a signal that no engine lists all
//! loaded clean, and would have surfaced only when an engine refused to start.
//! Measured: `pact check` on each mutation below printed `OK` before these checks.
//!
//! Each test copies `tests/trees/serving-records` (clean), changes one line,
//! and asserts the exact rule. The mutation each test names is the line
//! changed. Mutation, measured: making `records::check` return at once fails
//! every negative here; dropping the `cannot-combine` pass fails
//! `a_connector_that_refuses_pipeline_stages_is_refused_naming_both`; making
//! `unmet_needs` ignore `when-layout` fails
//! `the_fixture_and_the_minimal_tree_check_clean` (the fixture splits by `tp`
//! at 1, so `pp`'s need for `tp>1` must not apply).

mod serving_support;

use serving_support::*;

const TREE: &str = "serving-records";
const DEPLOYMENT: &str = "deployments/chat-split/deployment.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const CANNOT: &str = "serving/an-engine-that-cannot";

fn refused_once_at(changes: &[(&str, &str, &str)], rule: &str, at: &str) -> Outcome {
    let out = check(edited_all(TREE, changes));
    assert_refused(&out, rule);
    assert!(
        out.stdout.contains(at),
        "expected the refusal at {at}; it said:\n{}",
        out.stdout
    );
    out
}

#[test]
fn the_fixture_and_the_minimal_tree_check_clean() {
    assert_clean(&check(tree(TREE)));
    assert_clean(&check(tree("serving-minimal")));
}

/// Mutation: `work.write-output.kind: write-output` → `write-everything`.
#[test]
fn a_work_kind_no_engine_lists_is_refused_at_the_work() {
    let out = refused_once_at(
        &[(DEPLOYMENT, "kind: write-output", "kind: write-everything")],
        CANNOT,
        "deployment.yaml:5:",
    );
    assert_eq!(out.count(CANNOT), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'write-everything'") && out.stdout.contains("`read-input`"));
}

/// Mutation: the readers' `parallel: {pp: 2}` → `{sp: 2}` (an engine listing
/// only `tp` and `pp`).
#[test]
fn a_way_of_splitting_no_engine_lists_is_refused_at_the_axis() {
    let out = refused_once_at(
        &[(DEPLOYMENT, "parallel: {pp: 2}", "parallel: {sp: 2}")],
        CANNOT,
        "deployment.yaml:12:",
    );
    assert!(out.stdout.contains("'sp'"));
}

/// Mutation: the hand-off `kv` carries `activations` instead of `kv`.
#[test]
fn a_payload_no_engine_lists_is_refused_at_the_hand_off() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "carries: kv\n    every: request",
        "carries: activations\n    every: request",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'activations'"), "{}", out.stdout);
    assert!(
        out.stdout.contains("the pools 'readers' and 'writers'"),
        "both ends run one engine, so it is said once for both:\n{}",
        out.stdout
    );
}

/// Mutation: the hand-off travels `over: [nvlink-x]`, which neither the engine
/// nor the cluster lists — refused for the engine and for the cluster.
#[test]
fn a_transport_no_engine_lists_is_refused_at_the_hand_off() {
    let out = check(edited(TREE, DEPLOYMENT, "over: [rdma]", "over: [nvlink-x]"));
    assert_refused(&out, CANNOT);
    assert_eq!(out.count(CANNOT), 2, "{}", out.stdout);
    assert!(
        out.stdout.contains("the cluster 'site-b'"),
        "{}",
        out.stdout
    );
}

/// Mutation: the cluster's `over: [rdma, tcp]` → `[tcp]`; the engine still
/// lists `rdma`, so only the cluster's half is refused.
#[test]
fn a_transport_the_cluster_does_not_wire_is_refused() {
    let out = check(edited(
        TREE,
        "clusters/site-b/cluster.yaml",
        "over: [rdma, tcp]",
        "over: [tcp]",
    ));
    assert_refused(&out, CANNOT);
    assert_eq!(out.count(CANNOT), 1, "{}", out.stdout);
    assert!(out.stdout.contains("lists no way"), "{}", out.stdout);
}

/// Mutation: `precision: {weights: bf16}` → `{weights: fp4}`.
#[test]
fn a_number_format_no_engine_lists_is_refused() {
    let out = refused_once_at(
        &[(
            DEPLOYMENT,
            "precision: {weights: bf16}",
            "precision: {weights: fp4}",
        )],
        CANNOT,
        "deployment.yaml:24:",
    );
    assert!(out.stdout.contains("'fp4'"));
}

/// Mutation: `speaks: {tool-calls: json-calls, …}` → `xml-calls`.
#[test]
fn a_reader_no_engine_lists_is_refused() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "tool-calls: json-calls",
        "tool-calls: xml-calls",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'xml-calls'") && out.stdout.contains("`json-calls`"));
}

/// Mutation: `follows: queue-depth` → `follows: queue-length`.
#[test]
fn a_signal_no_engine_reports_is_refused() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "follows: queue-depth",
        "follows: queue-length",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'queue-length'") && out.stdout.contains("`queue-depth`"));
}

/// Mutation: `changes: [{does: scale, …}]` → `does: resize`.
#[test]
fn a_change_no_engine_can_make_is_refused() {
    let out = check(edited(TREE, DEPLOYMENT, "does: scale", "does: resize"));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'resize'"), "{}", out.stdout);
}

/// Mutation: the engine's `keeps: {kv: …}` is renamed `kv-pages`, so the kept
/// store `conversations` (kind `kv`, read by `readers`) keeps what it cannot.
#[test]
fn a_kind_of_kept_state_the_reading_engine_lacks_is_refused() {
    let out = check(edited(TREE, ENGINE, "keeps:\n  kv:", "keeps:\n  kv-pages:"));
    assert_refused(&out, CANNOT);
    assert!(
        out.stdout.contains("The kept store 'conversations'"),
        "{}",
        out.stdout
    );
}

/// Mutation: the hand-off's `protocol: kv/connector-a` → `kv/connector-b`,
/// whose token says `cannot-combine: [parallel-axes.pp]`, while `readers`
/// splits by `pp` — pipeline stages with a connector that refuses them.
#[test]
fn a_connector_that_refuses_pipeline_stages_is_refused_naming_both() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "protocol: kv/connector-a",
        "protocol: kv/connector-b",
    ));
    assert_refused(&out, CANNOT);
    assert_eq!(
        out.count(CANNOT),
        1,
        "only 'readers' uses pp:\n{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("'hand-off-protocol.kv/connector-b'")
            && out.stdout.contains("'parallel-axes.pp'"),
        "{}",
        out.stdout
    );
}

/// Mutation: the engine record gains `cannot-combine: ["parallel-axes.pp +
/// transports.rdma"]`; `readers` uses both.
#[test]
fn a_pair_the_engine_says_may_not_be_combined_is_refused() {
    let out = check(edited(
        TREE,
        ENGINE,
        "record-basis: exact\n",
        "record-basis: exact\ncannot-combine: [\"parallel-axes.pp + transports.rdma\"]\n",
    ));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("`cannot-combine:`"), "{}", out.stdout);
}

/// Mutation: `readers` splits by `tp: 2` as well as `pp: 2` (on four
/// devices), and `pp` `requires` `settings.pipeline.depth` `when-layout: tp>1`,
/// which nothing lists. With `tp` at 1 (the fixture) the need does not apply.
#[test]
fn a_need_that_applies_under_the_layout_and_is_not_listed_is_refused() {
    let out = check(edited(
        TREE,
        DEPLOYMENT,
        "unit: {devices-per-pod: 2, parallel: {pp: 2}}",
        "unit: {devices-per-pod: 4, parallel: {tp: 2, pp: 2}}",
    ));
    assert_refused(&out, CANNOT);
    assert!(
        out.stdout
            .contains("needs 'settings.pipeline.depth' when tp>1"),
        "{}",
        out.stdout
    );
}

/// Mutation: the need names `pipeline.depth` (no section), and its condition
/// is written `tp more than 1`.
#[test]
fn a_reference_or_condition_that_does_not_read_is_refused_in_the_record() {
    const RULE: &str = "serving/a-capability-reference-that-does-not-read";
    let out = check(edited(
        TREE,
        ENGINE,
        "{token: settings.pipeline.depth,",
        "{token: pipeline.depth,",
    ));
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("token-engine.yaml:"), "{}", out.stdout);
    let out = check(edited(
        TREE,
        ENGINE,
        "when-layout: \"tp>1\"",
        "when-layout: \"tp more than 1\"",
    ));
    assert_refused(&out, RULE);
    let out = check(edited(
        TREE,
        ENGINE,
        "cannot-combine: [parallel-axes.pp]",
        "cannot-combine: [parallel.pp]",
    ));
    assert_refused(&out, RULE);
}
