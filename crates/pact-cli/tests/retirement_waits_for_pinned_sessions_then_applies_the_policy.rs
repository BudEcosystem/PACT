//! Retirement waits for pinned sessions up to `finish-within`, then applies
//! the policy (docs/102 §8.5; §10 "long session against retirement").
//!
//! r13 says `sessions: {then: re-pin-at-turn-boundary, up-to: 10m}` and
//! `finish-within: 2h`. The retire of r12's units carries the policy as its
//! in-flight handling, and holds while sessions are pinned to r12 — up to
//! ten minutes of the op, and never past the plan's two hours — then
//! advances, the policy applied. With nothing pinned it advances at once.
//!
//! Mutation, measured: never waiting (the retire advancing whatever is
//! pinned) fails `pinned_sessions_hold_the_retire_up_to_the_policys_limit`;
//! waiting past `finish-within` (ignoring the plan's elapsed time) fails
//! `never_past_finish_within`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::time::Duration;

use pact_control::change::holds::holds;
use pact_control::change::{Advance, OpKind, PlanOp};
use pact_control::observed::{InFlight, Observed, PinnedSessions};
use plan_live::*;

fn retire() -> (PlanOp, Observed, String) {
    let (_root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let p = plan_of(&mut r13, &observed).plan;
    let op = p.ops.iter().find(|o| o.op == OpKind::Retire).unwrap().clone();
    assert_eq!(op.revision, r12.short());
    assert_eq!(op.in_flight.as_deref(), Some("re-pin-at-turn-boundary"));
    assert_eq!(op.drain_within.as_deref(), Some("10m"));
    (op, observed, r12.short())
}

fn pinned(mut o: Observed, revision: &str, n: u64) -> Observed {
    o.sessions = vec![PinnedSessions {
        revision: revision.to_string(),
        pinned: n,
        p95_remaining: Some("4m".to_string()),
    }];
    o
}

const MINUTE: Duration = Duration::from_secs(60);

#[test]
fn pinned_sessions_hold_the_retire_up_to_the_policys_limit() {
    let (op, observed, r12) = retire();
    let o = pinned(observed.clone(), &r12, 12);
    match holds(&op, &o, 5 * MINUTE) {
        Advance::Hold { why } => {
            assert!(why.contains("12 session(s) pinned"), "{why}");
            assert!(why.contains("up to 10m, then `re-pin-at-turn-boundary`"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(holds(&op, &o, 10 * MINUTE), Advance::Advance, "the policy applies at ten minutes");
    assert_eq!(holds(&op, &pinned(observed.clone(), "another", 12), MINUTE), Advance::Advance, "sessions of another revision do not hold it");
    assert_eq!(holds(&op, &observed, Duration::ZERO), Advance::Advance);
}

#[test]
fn never_past_finish_within() {
    let (op, observed, r12) = retire();
    let mut o = pinned(observed, &r12, 3);
    o.taken_at = 2 * 3600 + 1;
    o.in_flight = Some(InFlight {
        started_at: 0,
        ..InFlight::default()
    });
    assert_eq!(holds(&op, &o, MINUTE), Advance::Advance, "two hours of the plan have passed");
}
