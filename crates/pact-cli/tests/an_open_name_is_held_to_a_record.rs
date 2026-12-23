//! **An open name is held to a record** (docs/102 §4.5, §6.2: "an unknown
//! field, op or token refuses; nothing is ignored").
//!
//! A tuned value's `steered-by:` signals are metrics the engine reports, held
//! to its record's `metrics:` as `replicas.pools.<p>.follows` already was —
//! the pool's whose value it is, or every pool's for a value outside a pool —
//! so moving a deployment to an engine that reports no such signal is caught
//! (`serving/an-engine-that-cannot`). A route's `chooses-by[].scorer` is held
//! to `records/scorers/` in a catalogue that has that folder
//! (`serving/a-name-for-nothing`).
//!
//! Mutation, measured: drop the `decided` walk in `records.rs::uses_of` and
//! the two `steered_by` tests fail; make `refuse_unrecorded_scorers` return
//! at once and `a_scorer_with_no_record_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited_example, example};

const CANNOT: &str = "serving/an-engine-that-cannot";
const NOTHING: &str = "serving/a-name-for-nothing";

#[test]
fn a_package_steered_by_a_signal_no_engine_reports_is_refused() {
    let out = check(edited_example(&[(
        "packages/pd-split/2/package.yaml",
        "steered-by: [queue-wait]",
        "steered-by: [bogus-signal]",
    )]));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("steered by the signal 'bogus-signal'"), "{}", out.stdout);
}

#[test]
fn a_deployment_steered_by_a_signal_its_pool_s_engine_lacks_is_refused() {
    let out = check(edited_example(&[(
        "deployments/chat-a/deployment.yaml",
        "route:\n",
        "decided:\n  pools.together.settings.batch.max-running:\n    how: tuned\n    law: step-bounded\n    \
         within: [16, 256]\n    steered-by: [no-such-signal-anywhere]\nroute:\n",
    )]));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("'no-such-signal-anywhere'"), "{}", out.stdout);
}

#[test]
fn a_scorer_with_no_record_is_refused() {
    let out = check(edited_example(&[(
        "packages/pd-split/2/package.yaml",
        "{scorer: kv-transfer-cost, at: writers}",
        "{scorer: bogus-scorer, at: writers}",
    )]));
    assert_refused(&out, NOTHING);
    assert!(out.stdout.contains("the scorer 'bogus-scorer'"), "{}", out.stdout);
}

#[test]
fn every_signal_and_scorer_of_the_worked_catalogue_is_recorded() {
    assert_clean(&check_with(&["--deny-warnings"], example()));
}

// The codec a hand-off travels in, or a kept store is packed in, is a number
// format the engines at its ends list under `precisions:`.
//
// Mutation, measured: drop the two `packed-as` registrations in
// `records.rs::uses_of` and both tests below fail.

#[test]
fn a_kept_store_packed_in_a_codec_no_engine_lists_is_refused() {
    let out = check(edited_example(&[(
        "deployments/moe-pd/deployment.yaml",
        "    forgets: {after: 60s}\n",
        "    forgets: {after: 60s}\n    packed-as: zz-codec\n",
    )]));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("packed as 'zz-codec'"), "{}", out.stdout);
}

#[test]
fn a_hand_off_within_a_pool_packed_in_a_codec_its_engine_lacks_is_refused() {
    let out = check(edited_example(&[(
        "packages/wide-ep/1/package.yaml",
        "packed-as: fp8}",
        "packed-as: fp4}",
    )]));
    assert_refused(&out, CANNOT);
    assert!(out.stdout.contains("packed as 'fp4'"), "{}", out.stdout);
}
