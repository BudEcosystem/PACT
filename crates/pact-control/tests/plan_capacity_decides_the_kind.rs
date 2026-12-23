//! The planner reads the kind of plan off capacity (docs/102 §8.2, §8.3):
//! r12 (one pool of four to eight two-device units) → r13 (readers and
//! writers, floors one and two) on `site-full`, sixteen devices.
//!
//! - **spare** (eight free): the new pools need six devices → a surge,
//!   §8.3's DAG: reserve → build-pool → verify → shift (canary) → shift
//!   (ramp, held) → retire → release.
//! - **full** (r12 grown to eight units, nothing free): interleaved, `k = 5`
//!   (draining a sixth would leave two units serving, under
//!   `capacity-at-least(3)`).
//! - **none** (r12 at four, nothing free): refused, naming the invariant and
//!   the free devices.
//! - `revision.plan` overrides: `refuse` refuses, `surge` refuses rather
//!   than interleave, `interleaved` never surges.
//!
//! Mutation, measured (each run by hand on `plan.rs`, then restored):
//! `fits` always true (assume surge capacity) fails `a_full_site_interleaves`,
//! `no_capacity_refuses_naming_the_invariant_and_the_free_devices` and
//! `revision_plan_overrides_the_choice`;
//! searching `k` upwards (the smallest) fails `a_full_site_interleaves` with
//! `k = 1`; dropping the `plan: surge` refusal fails
//! `revision_plan_overrides_the_choice`.

mod plan_live;
mod support;

use pact_control::change::plan::{NEVER_LIVE, NO_PLAN, SURGE_WITHOUT_ROOM, plan};
use pact_control::change::{OpKind, PlanInput, PlanKind, Status};
use plan_live::*;

fn plan_of(r13: &mut Rev, observed: &pact_control::observed::Observed) -> pact_control::change::Plan {
    let renders = render_at(r13, observed, &TARGETS);
    let diff = diff_of(&r13.rd, &r13.lock, observed);
    let gate = pact_control::gate::GateDecision::default();
    plan(&PlanInput {
        target: &r13.rd,
        lock: &r13.lock,
        renders: &renders,
        observed,
        diff: &diff,
        gate: &gate,
    })
}

fn kinds(p: &pact_control::change::Plan) -> Vec<&'static str> {
    p.ops.iter().map(|o| o.op.word()).collect()
}

#[test]
fn spare_devices_surge() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_of(&mut r13, &spare(&r12));
    assert_eq!(p.status, Status::Ready, "{:#}", p.to_json());
    assert_eq!(p.kind, PlanKind::Surge);
    assert_eq!(kinds(&p), vec!["reserve", "build-pool", "verify", "shift-split", "shift-split", "retire", "release"]);
    assert_eq!(p.ops[0].fence, Some(2), "fenced one above the observed generation");
    assert_eq!(p.ops[0].units.len(), 3, "one reader and two writers reserved");
    assert_eq!(p.ops[1].pools, vec!["readers", "writers"]);
    assert_eq!(p.ops[3].steps, vec![0.01]);
    assert_eq!(p.ops[4].steps, vec![0.1, 0.5, 1.0]);
    assert_eq!(p.ops[4].holds_if.len(), 2);
    assert_eq!(p.ops[4].at_least_samples, Some(500));
    assert_eq!(p.ops[5].units.len(), 4, "every r12 unit retired");
    assert_eq!(p.ops[5].revision, r12.short());
    assert_eq!(p.ops[5].in_flight.as_deref(), Some("re-pin-at-turn-boundary"));
    let checks = &p.ops[2].checks;
    for c in ["routed-request", "hand-off-kv", "gateway-acks"] {
        assert!(checks.iter().any(|x| x == c), "verify checks {c}: {checks:?}");
    }
    assert!(p.keeps_true.iter().any(|k| k == "capacity-at-least(3)"), "{:?}", p.keeps_true);
    assert!(p.keeps_true.iter().any(|k| k == "at-least-one(role:readers)"));
    assert!(p.keeps_true.iter().any(|k| k.starts_with("ratio-bounded(readers:writers")));
}

#[test]
fn a_full_site_interleaves() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_of(&mut r13, &full(&r12));
    assert_eq!(p.status, Status::Ready, "{:#}", p.to_json());
    assert_eq!(p.kind, PlanKind::Interleaved);
    assert_eq!(p.k, Some(5), "{:#}", p.to_json());
    assert_eq!(
        kinds(&p),
        vec!["reserve", "drain", "rebuild", "verify", "shift-split", "shift-split", "retire", "release"],
        "{:#}",
        p.to_json()
    );
    let drain = &p.ops[1];
    assert_eq!(drain.units.len(), 5);
    assert_eq!(drain.revision, r12.short());
    let rebuild = &p.ops[2];
    assert_eq!(rebuild.disturbs, drain.units);
    assert_eq!(rebuild.units.len(), 3, "one reader and two writers from ten freed devices");
    assert_eq!(p.ops[4].steps, vec![0.01, 0.1, 0.5], "along the ramp, as far as the capacity built carries");
    assert_eq!(p.ops[5].steps, vec![1.0]);
    assert!(p.ops.iter().all(|o| o.op != OpKind::BuildPool), "an interleaved plan never builds beside");
}

#[test]
fn no_capacity_refuses_naming_the_invariant_and_the_free_devices() {
    let (_root, r12, mut r13) = r12_r13();
    let p = plan_of(&mut r13, &none(&r12));
    assert_eq!(p.status, Status::Refused, "{:#}", p.to_json());
    assert_eq!(p.kind, PlanKind::Refuse);
    assert!(p.ops.is_empty());
    let r = p.refusals.iter().find(|r| r.rule == NO_PLAN).unwrap_or_else(|| panic!("{:#}", p.to_json()));
    assert!(r.message().contains("capacity-at-least(3)"), "{}", r.message());
    assert!(r.available.contains("gpu-80g 0 of 16"), "{}", r.available);
    assert!(r.wanted.contains("6 more gpu-80g"), "{}", r.wanted);
}

#[test]
fn revision_plan_overrides_the_choice() {
    let (root, r12, _r13) = r12_r13();
    let with = |line: &str| r13_text().replacen("revision:\n", &format!("revision:\n  plan: {line}\n"), 1);
    let mut surge = compile_as(&root, &with("surge"));
    let p = plan_of(&mut surge, &full(&r12));
    assert!(p.refusals.iter().any(|r| r.rule == SURGE_WITHOUT_ROOM), "{:#}", p.to_json());
    let p = plan_of(&mut surge, &spare(&r12));
    assert_eq!(p.kind, PlanKind::Surge);

    let mut inter = compile_as(&root, &with("interleaved"));
    let p = plan_of(&mut inter, &spare(&r12));
    assert_eq!(p.kind, PlanKind::Interleaved, "{:#}", p.to_json());
    assert!(p.ops.iter().all(|o| o.op != OpKind::BuildPool));

    let mut never = compile_as(&root, &with("refuse"));
    let p = plan_of(&mut never, &spare(&r12));
    assert!(p.refusals.iter().any(|r| r.rule == NEVER_LIVE), "{:#}", p.to_json());
}

#[test]
fn one_target_from_one_observed_state_plans_byte_identically() {
    let (_root, r12, mut r13) = r12_r13();
    let a = plan_of(&mut r13, &full(&r12)).to_json().to_string();
    let b = plan_of(&mut r13, &full(&r12)).to_json().to_string();
    assert_eq!(a, b);
    let ids: Vec<String> = serde_json::from_str::<serde_json::Value>(&a).unwrap()["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap().to_string())
        .collect();
    let want: Vec<String> = (1..=ids.len()).map(|i| format!("o{i}")).collect();
    assert_eq!(ids, want);
}
