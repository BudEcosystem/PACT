//! docs/102 §15 test 18: a rollback pre-empts, and is gate-exempt only by key
//! (§8.4; §8.7 rules 4 and 6).
//!
//! r12 → r13 is under way (a surge, stopped at the canary step: r13 has 1%
//! of traffic). A regression is seen, and the rollback — r12's deployment
//! with `revision.restores: <r12>@<r12's lock digest>` — is planned from what
//! is observed:
//!
//! - it **pre-empts** r13's plan at rollback priority (`fencing.priority`),
//!   whatever r13's `when-superseded` says; and is planned forward: r12's
//!   units still running are already where it goes (kept, relabelled), r13's
//!   are retired, the stored render is re-applied and verified;
//! - it **skips the gate** whatever the gate decision says (even a full dark
//!   gate with no verdict), and is flagged `gate-exempt` when the restored
//!   revision's key computed now equals its stored verdict's key, else
//!   `ungated-rollback` — applied either way;
//! - **a rollback racing a forward change**: given together, the rollback
//!   goes first and the forward plan is superseded, in either order;
//! - a rollout planned while a rollback is in flight waits for it;
//! - a "rollback" whose own text adds a fallback model is not the revision
//!   it restores: refused (`serving/a-restore-that-is-not-the-stored-revision`),
//!   never gate-exempt by the restored revision's key.
//!
//! Mutation, measured: queueing the rollback behind the rollout (every
//! priority ranked equal in `change/supersede.rs` `rank`) makes it
//! supersede at r13's next op instead of pre-empting, and lets the change
//! given last win a race: `a_rollback_preempts_the_rollout_in_flight`,
//! `a_rollback_racing_a_forward_change_goes_first` and
//! `a_rollout_waits_for_a_rollback_in_flight` fail. Exempting whenever a
//! stored key exists (not comparing digests in `restore::exempt`) fails
//! `the_gate_is_skipped_by_key_and_flagged_otherwise`. Comparing only the
//! pools' signatures (not the whole compile output) in `restore::plan` fails
//! `a_rollback_that_adds_a_fallback_is_not_the_revision_it_restores`.

#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::restore::{self, RestoreInput};
use pact_control::change::supersede::race;
use pact_control::change::{OpKind, Plan, PlanInput, PlanKind, Priority, Status};
use pact_control::gate::{GateDecision, GateNeed, VerdictKey, VerdictState};
use pact_control::observed::Observed;
use plan_live::*;

struct Scene {
    r12: Rev,
    r13: Rev,
    rollback: Rev,
    forward: Rev,
    /// r13's plan stopped at its canary step.
    at: Observed,
}

fn scene() -> Scene {
    let (root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let older = plan_of(&mut r13, &observed);
    let canary = older.plan.ops.iter().position(|o| o.op == OpKind::ShiftSplit).unwrap() + 1;
    let at = boundary(&older, &observed, canary, None);
    assert!(at.slice.split_shares.iter().any(|(r, s)| *r == r13.short() && (*s - 0.01).abs() < 1e-9), "{:?}", at.slice.split_shares);
    let restored = format!("{}@{}", r12.short(), r12.lock.digest);
    let rollback = compile_as(&root, &rollback_text(&restored));
    let forward = compile_as(&root, &r14_text());
    Scene { r12, r13, rollback, forward, at }
}

fn key(d: &str) -> VerdictKey {
    VerdictKey {
        revision: "r".to_string(),
        bound_set: "b".to_string(),
        digest: d.to_string(),
        ..VerdictKey::default()
    }
}

fn full_dark_missing() -> GateDecision {
    GateDecision {
        need: GateNeed::Full,
        dark: true,
        verdict: VerdictState::Missing,
        ..GateDecision::default()
    }
}

/// The rollback of `s`, with the key computed now and the stored one.
fn rollback(s: &mut Scene, now: Option<&VerdictKey>, stored: Option<&VerdictKey>) -> (Plan, Planned) {
    let renders = render_at(&mut s.rollback, &s.at, &TARGETS);
    let diff = diff_of(&s.rollback.rd, &s.rollback.lock, &s.at);
    let gate = full_dark_missing();
    let input = PlanInput {
        target: &s.rollback.rd,
        lock: &s.rollback.lock,
        renders: &renders,
        observed: &s.at,
        diff: &diff,
        gate: &gate,
    };
    let plan = restore::plan(&RestoreInput {
        plan: input,
        key_now: now,
        stored_key: stored,
        realise: None,
    });
    let opts = pact_control::change::plan::Options {
        restored: Some(s.r12.short()),
        gate_exempt: Some(restore::exempt(now, stored)),
        ..Default::default()
    };
    let ctx = pact_control::change::plan::context(&PlanInput { target: &s.rollback.rd, lock: &s.rollback.lock, renders: &renders, observed: &s.at, diff: &diff, gate: &gate }, &opts);
    (plan.clone(), Planned { plan, ctx, diff, gate })
}

#[test]
fn a_rollback_preempts_the_rollout_in_flight() {
    let mut s = scene();
    let k = key("sha256:same");
    let (p, planned) = rollback(&mut s, Some(&k), Some(&k));
    assert_eq!(p.priority, Priority::Rollback);
    assert_eq!(p.status, Status::Ready, "{:#}", p.to_json());
    assert!(p.flags.iter().any(|f| *f == format!("pre-empts:{}", s.r13.short())), "{:?}", p.flags);
    assert!(p.ops.iter().all(|o| o.op != OpKind::Gate), "a rollback is never held at a gate");
    let built: usize = p.ops.iter().filter(|o| o.op == OpKind::BuildPool).map(|o| o.units.len()).sum();
    assert_eq!(built, 0, "r12's four units still run: nothing is rebuilt");
    assert!(p.ops.iter().any(|o| o.op == OpKind::BuildPool), "the stored render is re-applied");
    let retired: Vec<&String> = p.ops.iter().filter(|o| o.op == OpKind::Retire).flat_map(|o| o.units.iter()).collect();
    assert_eq!(retired.len(), 3, "r13's reader and two writers: {retired:?}");
    let end = run_all(&planned, &s.at).unwrap_or_else(|e| panic!("{e}\n{:#}", p.to_json()));
    converged_on(&end, &s.rollback.short()).unwrap();
}

#[test]
fn the_gate_is_skipped_by_key_and_flagged_otherwise() {
    let mut s = scene();
    let (same, other) = (key("sha256:one"), key("sha256:two"));
    let (exempt, _) = rollback(&mut s, Some(&same), Some(&same));
    assert!(exempt.flags.iter().any(|f| f == "gate-exempt"), "{:?}", exempt.flags);
    assert!(!exempt.flags.iter().any(|f| f == "ungated-rollback"));
    let (stale, _) = rollback(&mut s, Some(&same), Some(&other));
    assert!(stale.flags.iter().any(|f| f == "ungated-rollback"), "{:?}", stale.flags);
    assert_eq!(stale.status, Status::Ready, "applied all the same");
    let (unstored, _) = rollback(&mut s, Some(&same), None);
    assert!(unstored.flags.iter().any(|f| f == "ungated-rollback"));
    assert!(pact_control::change::dag::check(&stale).is_empty(), "an ungated rollback is no shift before its gate");
}

#[test]
fn a_rollback_of_a_revision_not_stored_is_refused() {
    let mut s = scene();
    s.at.running.retain(|r| r.short != s.r12.short());
    let k = key("sha256:same");
    let (p, _) = rollback(&mut s, Some(&k), Some(&k));
    assert_eq!(p.kind, PlanKind::Refuse);
    assert!(p.refusals.iter().any(|r| r.rule == restore::NOT_STORED), "{:#}", p.to_json());
}

#[test]
fn a_rollback_racing_a_forward_change_goes_first() {
    let mut s = scene();
    let k = key("sha256:same");
    let (back, _) = rollback(&mut s, Some(&k), Some(&k));
    let ahead = plan_of(&mut s.forward, &s.at).plan;
    assert_eq!(ahead.priority, Priority::Rollout);
    for order in [vec![ahead.clone(), back.clone()], vec![back.clone(), ahead.clone()]] {
        let ordered = race(order);
        assert_eq!(ordered[0].target.short, s.rollback.short());
        assert_eq!(ordered[0].status, Status::Ready);
        assert_eq!(ordered[1].target.short, s.forward.short());
        assert!(matches!(&ordered[1].status, Status::Held { why, .. } if why.contains("rollback")), "{:?}", ordered[1].status);
        assert!(ordered[1].flags.iter().any(|f| *f == format!("superseded-by:{}", s.rollback.short())));
    }
}

#[test]
fn a_rollout_waits_for_a_rollback_in_flight() {
    let mut s = scene();
    let mut at = s.at.clone();
    if let Some(f) = at.in_flight.as_mut() {
        f.revision = s.rollback.short();
        f.priority = "rollback".to_string();
        // The rollback has just started: none of its ops is done.
        f.done.clear();
        f.current = Some("o1".to_string());
        f.builds = Some(Vec::new());
    }
    let p = plan_of(&mut s.forward, &at).plan;
    assert!(matches!(&p.status, Status::Held { why, .. } if why.contains("rollback")), "{:?}", p.status);
}

#[test]
fn a_rollback_that_adds_a_fallback_is_not_the_revision_it_restores() {
    let (root, r12, mut r13) = r12_r13();
    let observed = spare(&r12);
    let older = plan_of(&mut r13, &observed);
    let canary = older.plan.ops.iter().position(|o| o.op == OpKind::ShiftSplit).unwrap() + 1;
    let at = boundary(&older, &observed, canary, None);
    let restored = format!("{}@{}", r12.short(), r12.lock.digest);
    let text = rollback_text(&restored).replacen(
        "route:\n",
        "callers:\n  standard:\n    falls-back-to: [chat-model-a]\n    falls-back-when: {statistic: share, over: 1m, more-than: \"0.05\"}\nroute:\n",
        1,
    );
    let mut back = compile_as(&root, &text);
    let renders = render_at(&mut back, &at, &TARGETS);
    let diff = diff_of(&back.rd, &back.lock, &at);
    let gate = full_dark_missing();
    let k = key("sha256:same");
    let p = restore::plan(&RestoreInput {
        plan: PlanInput {
            target: &back.rd,
            lock: &back.lock,
            renders: &renders,
            observed: &at,
            diff: &diff,
            gate: &gate,
        },
        key_now: Some(&k),
        stored_key: Some(&k),
        realise: None,
    });
    assert_eq!(p.kind, PlanKind::Refuse, "{:#}", p.to_json());
    let r = p.refusals.iter().find(|r| r.rule == restore::NOT_THE_STORED).unwrap_or_else(|| panic!("{:#}", p.to_json()));
    assert!(r.fact.contains("callers.standard.falls-back-to"), "{}", r.fact);
    assert!(!p.flags.iter().any(|f| f == "gate-exempt"));
}

/// A rollback planned after r13's interleaved plan on the full site has
/// drained r12 units: r12's drained units are not left drained for ever —
/// the rollback takes them over or retires them, and ends with nothing
/// drained.
///
/// Mutation, measured: `leftovers` returning only the old instances (not
/// the drained ones of a revision counted as the target) in
/// `change/plan.rs` fails this test.
#[test]
fn a_rollback_leaves_nothing_drained() {
    let (root, r12, mut r13) = r12_r13();
    let observed = full(&r12);
    let dark = GateDecision {
        need: GateNeed::Full,
        dark: true,
        verdict: VerdictState::Passed,
        ..GateDecision::default()
    };
    let older = plan_with_gate(&mut r13, &observed, Some(dark));
    let restored = format!("{}@{}", r12.short(), r12.lock.digest);
    let mut back = compile_as(&root, &rollback_text(&restored));
    let drains: Vec<usize> = older.plan.ops.iter().enumerate().filter(|(_, o)| o.op == OpKind::Drain).map(|(i, _)| i + 1).collect();
    assert!(!drains.is_empty(), "{:#}", older.plan.to_json());
    for done in drains {
        let at = boundary(&older, &observed, done, None);
        assert!(at.slice.units.iter().any(|u| u.drained), "boundary {done} has drained units");
        let renders = render_at(&mut back, &at, &TARGETS);
        let diff = diff_of(&back.rd, &back.lock, &at);
        let gate = full_dark_missing();
        let k = key("sha256:same");
        let input = PlanInput {
            target: &back.rd,
            lock: &back.lock,
            renders: &renders,
            observed: &at,
            diff: &diff,
            gate: &gate,
        };
        let p = restore::plan(&RestoreInput {
            plan: PlanInput { ..input },
            key_now: Some(&k),
            stored_key: Some(&k),
            realise: None,
        });
        assert_eq!(p.status, Status::Ready, "boundary {done}: {:#}", p.to_json());
        let opts = pact_control::change::plan::Options {
            restored: Some(r12.short()),
            gate_exempt: Some(true),
            ..Default::default()
        };
        let ctx = pact_control::change::plan::context(
            &PlanInput {
                target: &back.rd,
                lock: &back.lock,
                renders: &renders,
                observed: &at,
                diff: &diff,
                gate: &gate,
            },
            &opts,
        );
        let planned = Planned { plan: p, ctx, diff: diff.clone(), gate: gate.clone() };
        let end = run_all(&planned, &at).unwrap_or_else(|e| panic!("boundary {done}: {e}\n{:#}", planned.plan.to_json()));
        // Every unit runs the rollback (or r12, which it restores), all the
        // traffic goes to them, and nothing is left drained.
        let ours = [back.short(), r12.short()];
        assert!(end.instances.iter().all(|i| ours.contains(&i.revision)), "boundary {done}: {:?}", end.instances);
        let share: f64 = end.shares.iter().filter(|(r, _)| ours.contains(r)).map(|(_, v)| *v).sum();
        assert!((share - 1.0).abs() < 1e-9, "boundary {done}: {:?}", end.shares);
        assert!(end.instances.iter().all(|i| !i.drained), "boundary {done}: {:?}", end.instances);
    }
}
