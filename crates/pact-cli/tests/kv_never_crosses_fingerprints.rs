//! **Kept state never crosses fingerprints** — the static half (docs/102
//! §4.4, §5.4 (5); acceptance 102-21).
//!
//! Every kept entry is keyed by the state fingerprint — the model, tokenizer,
//! cache number format, block size, head layout, parallel layout, engine wire
//! format and salt epoch — so a revision with another fingerprint never reads
//! an entry written under this one. `valid-while` left out means exactly
//! that. Writing it narrower is the refusal,
//! `serving/a-keep-shared-across-fingerprints`, for a keep read beyond one
//! unit (a tier at `scope: node` or wider, `medium: remote-pool`, a `store:`)
//! or shared between requests (`shared-as:` other than `private`): an entry
//! keyed by its prefix alone would be read under another model. A keep inside
//! one unit and private may say what it likes.
//!
//! The same fixture holds the store's name to `records/stores/`
//! (`serving/a-name-for-nothing`).
//!
//! The hole, measured before: `valid-while: [weights, tokenizer]` — docs/101's
//! own old default — loaded clean on a store shared across the site.
//!
//! Mutation (docs/102 test 21: "key a shared tier by prefix alone"),
//! measured: drop the `fingerprint` test in `serving/topology.rs` (treat
//! every written list as keyed) and the three refusals below fail; accept
//! every store name and `a_store_no_record_describes_is_a_name_for_nothing`
//! fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-split";
const REMOTE: &str = "deployments/remote/deployment.yaml";
const SPLIT: &str = "deployments/split/deployment.yaml";
const RULE: &str = "serving/a-keep-shared-across-fingerprints";
const SHARED: &str = "    shared-as: dedup\n";

#[test]
fn a_shared_store_keyed_without_the_fingerprint_is_refused() {
    let said = check(edited(
        TREE,
        REMOTE,
        SHARED,
        "    shared-as: dedup\n    valid-while: [weights, tokenizer]\n",
    ));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains("without `fingerprint`"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_shared_store_keyed_by_prefix_alone_is_refused() {
    assert_refused(
        &check(edited(
            TREE,
            REMOTE,
            SHARED,
            "    shared-as: dedup\n    valid-while: [prefix]\n",
        )),
        RULE,
    );
}

#[test]
fn a_machine_tier_keyed_without_the_fingerprint_is_refused() {
    // Private, and kept on the machine beside the unit: still beyond one unit.
    assert_refused(
        &check(edited(
            TREE,
            SPLIT,
            "    found-by: session-prefix\n",
            "    found-by: session-prefix\n    valid-while: [weights]\n",
        )),
        RULE,
    );
}

#[test]
fn the_fingerprint_written_or_left_out_is_clean() {
    assert_clean(&check(edited(
        TREE,
        REMOTE,
        SHARED,
        "    shared-as: dedup\n    valid-while: [weights, tokenizer, fingerprint]\n",
    )));
    // The fixture leaves it out: every entry is keyed by the whole fingerprint.
    assert_clean(&check(serving_support::tree(TREE)));
}

#[test]
fn a_private_keep_inside_one_unit_may_say_what_it_likes() {
    assert_clean(&check(edited_all(
        TREE,
        &[
            (
                SPLIT,
                "      host: {medium: host, scope: node, holds: 256 GiB}\n",
                "",
            ),
            (
                SPLIT,
                "    found-by: session-prefix\n",
                "    found-by: session-prefix\n    valid-while: [weights]\n    shared-as: private\n",
            ),
            // Nothing beyond the unit to reload from.
            (
                SPLIT,
                "  reload:\n    from: conversations\n    to: readers\n    carries: kv\n    every: turn\n",
                "",
            ),
        ],
    )));
}

#[test]
fn a_store_no_record_describes_is_a_name_for_nothing() {
    let said = check(edited(TREE, REMOTE, "store: shared-kv", "store: other-kv"));
    assert_refused(&said, "serving/a-name-for-nothing");
    assert!(
        said.stdout.contains("Name one of shared-kv"),
        "{}",
        said.stdout
    );
}
