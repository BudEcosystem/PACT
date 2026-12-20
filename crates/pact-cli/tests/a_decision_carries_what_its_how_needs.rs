//! **A decision carries what its `how:` needs** (docs/101 §4.10, docs/102
//! §5.1).
//!
//! `pinned` needs `source:`; `derived` needs `law:` and `inputs:`; `tuned`
//! needs `law:` (docs/102 §5.1: every tuned or derived value names a
//! law-kernel member — docs/101's `by:` stays optional); `free` needs
//! `within:` and `for:`. The pairings are the schema's `needed-when:` on
//! `decision.how`, and each missing one is `schema/missing-companion`. A free
//! value's margin is one figure, 0 < ε ≤ 0.25, and its `for:` is a promise the
//! deployment makes: `serving/a-free-value-held-to-nothing`.
//!
//! Mutation, measured: drop `law: [tuned, derived]`, `inputs: derived`,
//! `within: free` or `for: free` from `decision.how`'s `needed-when:` and the
//! matching test below fails; make `check_free` in `serving/time.rs` return at
//! once and the two `free` tests that expect `FREE` fail.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, check_with, edited_all, edited_example};

const COMPANION: &str = "schema/missing-companion";
const FREE: &str = "serving/a-free-value-held-to-nothing";
const PD: &str = "packages/pd-split/2/package.yaml";
const MINIMAL: &str = "serving-minimal";
const CHAT_PD: &str = "deployments/chat-pd/deployment.yaml";

#[test]
fn a_bare_derived_decision_is_refused_for_its_law_and_its_inputs() {
    let out = check(edited_example(&[(PD, "    how: tuned\n    law: follow-ratio\n    steered-by: [queue-wait]\n", "    how: derived\n")]));
    assert_refused(&out, COMPANION);
    assert!(out.stdout.contains("'law' is not set"), "{}", out.stdout);
    assert!(out.stdout.contains("'inputs' is not set"), "{}", out.stdout);
}

#[test]
fn a_tuned_decision_with_no_law_is_refused() {
    let out = check(edited_example(&[(PD, "    law: follow-ratio\n", "")]));
    assert_refused(&out, COMPANION);
    assert!(out.stdout.contains("'how' says 'tuned', and 'law' is not set"), "{}", out.stdout);
}

#[test]
fn a_free_decision_with_no_margin_or_promise_is_refused() {
    let out = check(edited_all(MINIMAL, &[(CHAT_PD, "    within: [0.05]\n    for: first-reply-within\n", "")]));
    assert_refused(&out, COMPANION);
    assert!(out.stdout.contains("'within' is not set"), "{}", out.stdout);
    assert!(out.stdout.contains("'for' is not set"), "{}", out.stdout);
}

#[test]
fn a_free_margin_outside_the_quarter_is_refused() {
    for margin in ["[0.9]", "[0]", "[0.05, 0.1]", "[-0.1]"] {
        let out = check(edited_all(MINIMAL, &[(CHAT_PD, "within: [0.05]", &format!("within: {margin}"))]));
        assert_refused(&out, FREE);
    }
}

#[test]
fn a_free_value_for_a_promise_not_made_is_refused() {
    let out = check(edited_all(MINIMAL, &[(CHAT_PD, "for: first-reply-within", "for: banana-promise")]));
    assert_refused(&out, FREE);
    assert!(out.stdout.contains("'banana-promise'"), "{}", out.stdout);
}

#[test]
fn every_decision_that_carries_its_companions_loads_clean() {
    assert_clean(&check_with(&["--deny-warnings"], serving_support::tree(MINIMAL)));
    assert_clean(&check_with(&["--deny-warnings"], serving_support::example()));
    // The widest margin is allowed.
    let out = check_with(&["--deny-warnings"], edited_all(MINIMAL, &[(CHAT_PD, "within: [0.05]", "within: [0.25]")]));
    assert_clean(&out);
}
