//! **A hand-off the route needs is written, or the deployment is refused**
//! (docs/101 §6.3, §8.1 rules 3, 4 and 6, acceptance 4; docs/102 §6.2, §6.6).
//!
//! A deployment does not list the hand-offs it needs: they follow from which
//! pool runs which work and the route between the works. A route step whose
//! two works run on two pools must be carried by a written hand-off — saying
//! how: over what, by which connector — or the check refuses it with
//! `serving/a-hand-off-nobody-carries`, in the words of docs/101 §8.1's first
//! example. Around that rule sit the ones about what a hand-off says:
//!
//! - it must carry what the step carries (`activations` is not `kv`), and a
//!   hand-off written `how: in-place` cannot join two pools;
//! - an engine's own working state needs a connector: no `protocol:` and no
//!   record entry to fill one in is `serving/engine-state-with-no-protocol`;
//!   a `protocol:` the engines' records do not list, with no stage contract,
//!   is `serving/a-derived-edge-with-no-completion` (docs/102 §6.2's example);
//! - to and from a keep it carries the keep's `kind`
//!   (`serving/a-cache-carrying-the-wrong-thing`);
//! - one that joins two ends nothing joins is a warning
//!   (`serving/a-hand-off-nothing-needs`);
//! - its `link-class:` is one the cluster has (`serving/a-name-for-nothing`).
//!
//! A pool written `outside: yes` is run by somebody else: the step into it
//! needs no hand-off of the deployment's own.
//!
//! The hole, measured before: the route step `read-input → write-output`
//! across `readers` and `writers` loaded clean with its `kv` hand-off deleted
//! (the topology module was empty), and so did every case below.
//!
//! Mutations, each measured alone (docs/101 test 4: "accept a route whose
//! consecutive work runs on two pools with no hand-off"):
//!
//! - `completion` in `serving/edges.rs` accepting any hand-off between the
//!   two pools whatever it carries and however it is made:
//!   `a_hand_off_carrying_something_else_is_refused` and
//!   `a_hand_off_read_in_place_joins_no_two_pools` fail;
//! - `needs_completion` answering yes for a pool written `outside: yes`:
//!   `a_step_into_a_pool_run_by_somebody_else_needs_no_hand_off` fails;
//! - in `serving/topology.rs`, the record's common `kv/…` entry never
//!   resolving a hand-off that names no connector:
//!   `engine_state_with_no_protocol_and_no_record_entry_is_refused` fails
//!   (the check passes); a written connector always accepted:
//!   `a_connector_no_record_lists_is_refused_as_docs_102_says` fails; a
//!   cache's `carries` never compared, or its kind never looked up:
//!   `a_hand_off_to_a_cache_carries_what_the_cache_keeps`,
//!   `a_cache_of_something_no_reading_engine_keeps_is_refused` fail; every
//!   hand-off counted as needed: `a_hand_off_nothing_needs_is_a_warning`
//!   fails; every link class accepted:
//!   `a_link_class_the_cluster_lacks_is_a_name_for_nothing` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited, edited_all, tree};

const TREE: &str = "serving-split";
const SPLIT: &str = "deployments/split/deployment.yaml";
const ENGINE: &str = "engines/token-engine.yaml";
const NOBODY: &str = "serving/a-hand-off-nobody-carries";

const KV: &str = "  kv:
    from: readers
    to: writers
    carries: kv
    every: request
    over: [rdma]
    protocol: kv/connector-a
    link-class: in-rack
";

#[test]
fn the_two_pool_fixture_checks_clean() {
    assert_clean(&check_with(&["--deny-warnings"], tree(TREE)));
}

#[test]
fn a_step_across_two_pools_with_no_hand_off_is_refused_in_plain_words() {
    let said = check(edited(TREE, SPLIT, KV, ""));
    assert_refused(&said, NOBODY);
    assert_eq!(said.count(NOBODY), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains(
            "'write-output' runs on 'writers' and 'read-input' runs on 'readers', and nothing \
             carries 'kv' from one to the other."
        ),
        "{}",
        said.stdout
    );
    assert!(said.stdout.contains("Add a hand-off"), "{}", said.stdout);
    assert!(
        said.stdout
            .contains("from: readers, to: writers, carries: kv, every: request, over: [rdma]"),
        "{}",
        said.stdout
    );
    // One mistake, one message: the step is not refused again as a may-edge.
    assert_eq!(
        said.count("serving/a-derived-edge-with-no-completion"),
        0,
        "{}",
        said.stdout
    );
}

#[test]
fn a_hand_off_carrying_something_else_is_refused() {
    let said = check(edited(
        TREE,
        SPLIT,
        "{from: read-input, to: write-output, carries: kv}",
        "{from: read-input, to: write-output, carries: activations}",
    ));
    assert_refused(&said, NOBODY);
    assert!(
        said.stdout
            .contains("The hand-off 'kv' between them carries 'kv', not 'activations'."),
        "{}",
        said.stdout
    );
}

#[test]
fn a_hand_off_read_in_place_joins_no_two_pools() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    protocol: kv/connector-a\n",
        "    protocol: kv/connector-a\n    how: in-place\n",
    ));
    assert_refused(&said, NOBODY);
    assert!(said.stdout.contains("`how: in-place`"), "{}", said.stdout);
}

#[test]
fn a_hand_off_pushed_or_pulled_carries_the_step() {
    for how in ["push", "pull", "query"] {
        assert_clean(&check(edited(
            TREE,
            SPLIT,
            "    protocol: kv/connector-a\n",
            &format!("    protocol: kv/connector-a\n    how: {how}\n"),
        )));
    }
}

#[test]
fn a_step_into_a_pool_run_by_somebody_else_needs_no_hand_off() {
    let said = check(edited_all(
        TREE,
        &[
            (SPLIT, KV, ""),
            (
                SPLIT,
                "    can-run: [write-output]\n",
                "    can-run: [write-output]\n    outside: yes\n",
            ),
        ],
    ));
    assert_eq!(said.count(NOBODY), 0, "{}", said.stdout);
    assert_eq!(
        said.count("serving/a-derived-edge-with-no-completion"),
        0,
        "{}",
        said.stdout
    );
}

#[test]
fn a_connector_no_record_lists_is_refused_as_docs_102_says() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    protocol: kv/connector-a\n",
        "    protocol: kv/connector-b\n",
    ));
    let rule = "serving/a-derived-edge-with-no-completion";
    assert_refused(&said, rule);
    assert_eq!(said.count(rule), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains(
            "lists neither a stage contract nor a hand-off protocol for 'kv/connector-b'"
        ),
        "{}",
        said.stdout
    );
    assert_eq!(
        said.count("serving/engine-state-with-no-protocol"),
        0,
        "{}",
        said.stdout
    );
    // The connector's short name reads the same.
    assert_refused(
        &check(edited(
            TREE,
            SPLIT,
            "    protocol: kv/connector-a\n",
            "    protocol: connector-b\n",
        )),
        rule,
    );
}

#[test]
fn a_stage_contract_carries_any_connector() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (
                SPLIT,
                "    protocol: kv/connector-a\n",
                "    protocol: kv/connector-b\n",
            ),
            (
                ENGINE,
                "metrics:\n",
                "stage-contract: {source: \"the engine's manual, the stage contract\"}\nmetrics:\n",
            ),
        ],
    )));
}

#[test]
fn engine_state_with_no_protocol_and_no_record_entry_is_refused() {
    // The records list no `kv/…` entry to fill the connector in, and the
    // hand-off names none.
    let said = check(edited_all(
        TREE,
        &[
            (SPLIT, "    protocol: kv/connector-a\n", ""),
            (
                ENGINE,
                "  kv/connector-a:\n",
                "  activations/connector-a:\n",
            ),
        ],
    ));
    let rule = "serving/engine-state-with-no-protocol";
    assert_refused(&said, rule);
    assert!(
        said.stdout.contains(
            "The hand-off 'kv' carries 'kv', which is an engine's own working state, and it \
             names no `protocol:`"
        ),
        "{}",
        said.stdout
    );
    // One mistake, one message: the hand-off that names no connector is not
    // also refused for naming one the records lack (that is the `swap`
    // deployment's 'forward' and 'backward', which do name one).
    assert!(
        !said.stdout.contains("The hand-off 'kv' moves"),
        "{}",
        said.stdout
    );
}

#[test]
fn engine_state_the_record_can_move_needs_no_written_protocol() {
    assert_clean(&check(edited(
        TREE,
        SPLIT,
        "    protocol: kv/connector-a\n",
        "",
    )));
}

#[test]
fn a_hand_off_to_a_cache_carries_what_the_cache_keeps() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    from: conversations\n    to: readers\n    carries: kv\n",
        "    from: conversations\n    to: readers\n    carries: activations\n",
    ));
    assert_refused(&said, "serving/a-cache-carrying-the-wrong-thing");
}

#[test]
fn a_cache_of_something_no_reading_engine_keeps_is_refused() {
    // Read only by the pool a request starts on (its scorer names no `at:`,
    // and no hand-off or home names a reader): this rule says it.
    let said = check(edited_all(
        TREE,
        &[
            (SPLIT, "    kind: kv\n", "    kind: pictures\n"),
            (
                SPLIT,
                "      host: {medium: host, scope: node, holds: 256 GiB}\n",
                "",
            ),
            (
                SPLIT,
                "  reload:\n    from: conversations\n    to: readers\n    carries: kv\n    every: turn\n",
                "",
            ),
        ],
    ));
    let rule = "serving/a-cache-carrying-the-wrong-thing";
    assert_refused(&said, rule);
    assert_eq!(said.count(rule), 1, "{}", said.stdout);
    assert!(
        said.stdout
            .contains("'conversations' keeps 'pictures', and no engine that reads it lists"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_cache_kind_a_named_reader_lacks_is_said_once() {
    // The reload names the reader: the engine check (the records rules) says it, and this
    // rule does not say it again.
    let said = check(edited_all(
        TREE,
        &[
            (SPLIT, "    kind: kv\n", "    kind: pictures\n"),
            (SPLIT, "    to: readers\n    carries: kv\n", "    to: readers\n"),
        ],
    ));
    assert!(!said.ok, "{}", said.stdout);
    assert_eq!(
        said.count("serving/a-cache-carrying-the-wrong-thing"),
        0,
        "{}",
        said.stdout
    );
}

#[test]
fn a_hand_off_nothing_needs_is_a_warning() {
    let rule = "serving/a-hand-off-nothing-needs";
    let said = check(edited(
        TREE,
        SPLIT,
        "  reload:\n",
        "  back:\n    from: writers\n    to: readers\n    carries: kv\n    every: request\n  reload:\n",
    ));
    assert!(said.ok, "a warning, not a refusal:\n{}", said.stdout);
    assert_eq!(said.severity_of(rule), Some("warning"), "{}", said.stdout);
    assert_eq!(said.count(rule), 1, "{}", said.stdout);
    assert!(!check_with(&["--deny-warnings"], edited(
        TREE,
        SPLIT,
        "  reload:\n",
        "  back:\n    from: writers\n    to: readers\n    carries: kv\n    every: request\n  reload:\n",
    ))
    .ok);
}

#[test]
fn a_link_class_the_cluster_lacks_is_a_name_for_nothing() {
    let said = check(edited(
        TREE,
        SPLIT,
        "    link-class: in-rack\n",
        "    link-class: in-row\n",
    ));
    assert_refused(&said, "serving/a-name-for-nothing");
    assert!(
        said.stdout.contains("Name one of in-rack."),
        "{}",
        said.stdout
    );
}

// A hand-off moves inside one pool's unit (`within:`) or between two ends
// (`from:`/`to:`), never both (`serving/a-hand-off-with-two-shapes`); and one
// `within:` a pool that does not exist is the schema's refusal alone, with no
// warning describing that pool's unit.
//
// Mutation, measured: drop the two-shapes branch of
// `topology.rs::nothing_needs` and `a_hand_off_with_both_shapes_is_refused`
// fails; drop the `pool(d, &within).is_none()` skip and
// `a_hand_off_within_nothing_draws_one_message` fails.

#[test]
fn a_hand_off_with_both_shapes_is_refused() {
    let out = serving_support::check(serving_support::edited_example(&[(
        "packages/wide-ep/1/package.yaml",
        "dispatch: {within: experts,",
        "dispatch: {within: experts, from: experts, to: experts,",
    )]));
    serving_support::assert_refused(&out, "serving/a-hand-off-with-two-shapes");
}

#[test]
fn a_hand_off_within_nothing_draws_one_message() {
    let out = serving_support::check(serving_support::edited_example(&[(
        "deployments/moe-pd/deployment.yaml",
        "route:\n",
        "hand-offs:\n  stray: {within: ghost, carries: kv, every: layer, over: [rdma]}\nroute:\n",
    )]));
    assert!(!out.ok, "{}", out.stdout);
    assert_eq!(out.count("serving/a-hand-off-nothing-needs"), 0, "{}", out.stdout);
}

/// An engine's own working state handed between pools that load different
/// models (`serving/engine-state-across-models`): the receiver would read
/// another model's numbers. Measured before: the wide-ep fixture with its
/// readers on another model loaded clean unless pd-split's `must-hold` was
/// in play.
///
/// Mutation, measured: make `topology.rs::state_across_models` return at
/// once and this test fails.
#[test]
fn engine_state_handed_across_models_is_refused() {
    let tree = serving_support::tree("serving-split");
    let catalog = std::fs::read_to_string(tree.join("catalog.yaml")).unwrap();
    let row = catalog.find("  chat-model-a:").unwrap();
    let rest = &catalog[row..];
    let end = rest[3..].find("\n  ").map_or(rest.len(), |i| i + 3);
    let twin = rest[..end].replacen("chat-model-a:", "chat-model-z:", 1);
    let out = serving_support::check(serving_support::edited_all(
        "serving-split",
        &[
            ("catalog.yaml", &rest[..end], &format!("{}\n{twin}", &rest[..end])),
            ("deployments/split/deployment.yaml", "    models: [chat-model-a]\n    unit: {devices-per-pod: 1", "    models: [chat-model-z]\n    unit: {devices-per-pod: 1"),
        ],
    ));
    serving_support::assert_refused(&out, "serving/engine-state-across-models");
}
