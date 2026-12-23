//! Which rung of the start-up ladder to try next (docs/101 §4.11f): the
//! first one not yet tried whose `when:` names what failed, else the stock
//! rung — the engine's own defaults alone — while it is not spent; else
//! none. The fixture `tests/trees/serving-agent` writes three rungs:
//! `boot-failed:out-of-device-memory`, `node-memory`, and `device-count`
//! with `stock: yes`.
//!
//! Mutation, measured: `next_rung` ignoring `tried` fails
//! `a_spent_rung_is_not_tried_again`; not falling back to the stock rung
//! fails `whatever_failed_the_stock_rung_is_last`; reading `stock` only as a
//! JSON boolean (the fields table holds the word `yes`) fails
//! `the_ladder_is_read_from_the_fields_table`.

mod support;

use camino::Utf8PathBuf;
use pact_control::agent::rungs::{ladder, next_rung};
use pact_loader::serving::resolved::ResolvedDeployment;

fn assist() -> ResolvedDeployment {
    let root = Utf8PathBuf::from_path_buf(support::repo().join("tests/trees/serving-agent")).unwrap();
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    support::compile(&c, "assist").0
}

#[test]
fn the_ladder_is_read_from_the_fields_table() {
    let rungs = ladder(&assist());
    let whens: Vec<&str> = rungs.iter().map(|r| r.when.as_str()).collect();
    assert_eq!(whens, ["boot-failed:out-of-device-memory", "node-memory", "device-count"]);
    assert_eq!(rungs.iter().map(|r| r.stock).collect::<Vec<_>>(), [false, false, true]);
    assert!(rungs.iter().all(|r| !r.because.is_empty()));
}

#[test]
fn the_rung_that_names_the_failure_is_next() {
    let rd = assist();
    assert_eq!(next_rung(&rd, "boot-failed:out-of-device-memory", 0), Some(0));
    assert_eq!(next_rung(&rd, "node-memory", 0), Some(1));
    assert_eq!(next_rung(&rd, "device-count", 0), Some(2));
}

#[test]
fn a_spent_rung_is_not_tried_again() {
    let rd = assist();
    assert_eq!(next_rung(&rd, "node-memory", 2), Some(2), "past its own rung, only the stock rung is left");
    assert_eq!(next_rung(&rd, "node-memory", 3), None, "every rung spent");
}

#[test]
fn whatever_failed_the_stock_rung_is_last() {
    let rd = assist();
    assert_eq!(next_rung(&rd, "boot-failed:out-of-device-memory", 1), Some(2));
    assert_eq!(next_rung(&rd, "a-check-nobody-named", 0), Some(2));
    assert_eq!(next_rung(&ResolvedDeployment::default(), "node-memory", 0), None, "no ladder, no rung");
}
