//! `restore` (docs/102 §8.4): a rollback names the revision it puts back,
//! finds its stored compile output in the observed state, and finds the
//! verdict the catalogue stores for it.
//!
//! - `restored` finds a stored revision by lock digest and label (or
//!   deployment digest), never by one alone;
//! - `stored_verdict` reads a `verdicts/<name>.yaml` whose key's revision
//!   ends `@<lock digest>`, and only that one.
//!
//! Mutation, measured: matching a stored revision by label alone fails
//! `a_stored_revision_is_found_by_its_lock_and_its_name`; matching a verdict
//! by any key fails `the_stored_verdict_is_the_restored_revisions`.

mod support;

use pact_control::change::restore::{restored, stored_verdict};
use pact_control::observed::StoredRevision;
use support::*;

fn digest(c: char) -> String {
    format!("sha256:{}", c.to_string().repeat(64))
}

#[test]
fn a_stored_revision_is_found_by_its_lock_and_its_name() {
    let stored = vec![
        StoredRevision {
            short: "aaaaaaaaaaaa".into(),
            spec: digest('1'),
            lock: Some(digest('a')),
            ..StoredRevision::default()
        },
        StoredRevision {
            short: "bbbbbbbbbbbb".into(),
            spec: digest('2'),
            lock: Some(digest('b')),
            ..StoredRevision::default()
        },
    ];
    assert_eq!(restored(&format!("aaaaaaaaaaaa@{}", digest('a')), &stored).map(|r| r.short.as_str()), Some("aaaaaaaaaaaa"));
    assert_eq!(restored(&format!("{}@{}", digest('2'), digest('b')), &stored).map(|r| r.short.as_str()), Some("bbbbbbbbbbbb"));
    assert!(restored(&format!("aaaaaaaaaaaa@{}", digest('b')), &stored).is_none(), "a label and another's lock");
    assert!(restored("aaaaaaaaaaaa", &stored).is_none());
}

fn verdict(revision: &str, d: &str) -> String {
    format!(
        "key:\n  revision: \"{revision}\"\n  bound-set: \"sha256:{b}\"\n  digest: \"{d}\"\ngate: full\nresults:\n  refund-desk: {{passed: yes, cases-run: 6}}\n",
        b = "c".repeat(64)
    )
}

#[test]
fn the_stored_verdict_is_the_restored_revisions() {
    let lock = digest('a');
    let root = overlay(
        "",
        &[
            ("verdicts/other.yaml", "", &verdict(&format!("{}@{}", digest('9'), digest('b')), "sha256:other")),
            ("verdicts/restored.yaml", "", &verdict(&format!("{}@{lock}", digest('9')), "sha256:mine")),
        ],
    );
    let c = checked(&root);
    let cat = c.catalogue();
    let k = stored_verdict(&cat, &lock).expect("the restored revision's verdict");
    assert_eq!(k.digest, "sha256:mine");
    assert!(stored_verdict(&cat, &digest('e')).is_none());
}
