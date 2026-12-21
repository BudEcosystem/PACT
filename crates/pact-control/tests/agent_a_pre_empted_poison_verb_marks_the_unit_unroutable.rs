//! What a pre-empted call leaves, and what a unit does when the lease on it
//! runs out mid-call, read from the verb's token (docs/102 §6.4, §10 "a
//! `poison-unit` verb pre-empted"): a pre-empted `poison-unit` verb marks the
//! unit unroutable and it is replaced at its own revision; an `abort-safe`
//! one aborts with the unit still routable; a `completes` one finishes.
//!
//! Mutation, measured: `after_pre_emption` reading `poison-unit` as
//! `Aborted` fails `a_pre_empted_poison_verb_marks_the_unit_unroutable`;
//! reading an unknown word as `Aborted` (failing open) fails
//! `a_word_the_kernel_does_not_have_fails_closed`; `on_lease_expiry` reading
//! every word as `Hold` fails `on_lease_expiry_follows_the_token`.

mod support;

use camino::Utf8PathBuf;
use pact_control::agent::call::{LeaseOutcome, Outcome, realise};
use pact_control::agent::{CallShape, VerbCall, after_pre_emption, on_lease_expiry};

fn calls(verbs: &[&str]) -> Vec<VerbCall> {
    let root = Utf8PathBuf::from_path_buf(support::repo().join("tests/trees/serving-agent")).unwrap();
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, _) = support::compile(&c, "assist");
    verbs
        .iter()
        .map(|v| realise(&rd, "together", v, &c.catalogue()).unwrap_or_else(|r| panic!("{v}: {}", r.message())))
        .collect()
}

#[test]
fn a_pre_empted_poison_verb_marks_the_unit_unroutable() {
    let [resize, drain, replace] = <[VerbCall; 3]>::try_from(calls(&["resize", "drain", "replace"])).unwrap();
    let o = after_pre_emption(&resize);
    assert_eq!(o, Outcome::Unroutable);
    assert!(!o.routable());
    assert!(o.replaced_at_own_revision(), "replaced at its own revision, never the target's");
    let o = after_pre_emption(&drain);
    assert_eq!(o, Outcome::Aborted);
    assert!(o.routable() && !o.replaced_at_own_revision());
    assert_eq!(after_pre_emption(&replace), Outcome::Completes);
    assert!(after_pre_emption(&replace).routable());
}

#[test]
fn a_word_the_kernel_does_not_have_fails_closed() {
    let call = VerbCall {
        verb: "drain".into(),
        shape: CallShape::Unsupported,
        needs_first: vec![],
        if_pre_empted: "maybe".into(),
        on_lease_expiry: "maybe".into(),
        reversible: false,
    };
    assert_eq!(after_pre_emption(&call), Outcome::Unroutable);
    assert_eq!(on_lease_expiry(&call), LeaseOutcome::Hold);
}

#[test]
fn on_lease_expiry_follows_the_token() {
    let [drain, replace, describe] = <[VerbCall; 3]>::try_from(calls(&["drain", "replace", "describe"])).unwrap();
    assert_eq!(on_lease_expiry(&drain), LeaseOutcome::Resume);
    assert_eq!(on_lease_expiry(&replace), LeaseOutcome::Hold);
    assert_eq!(on_lease_expiry(&describe), LeaseOutcome::Nothing);
    assert_eq!(LeaseOutcome::Resume.word(), "resume");
    assert_eq!(Outcome::WORDS.len(), 3);
}
