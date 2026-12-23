//! docs/102 §8.3 and §8.1's T row: aggregated to disaggregated with the same
//! model is a change of topology, "smoke always": the class is
//! exact-up-to-numerics, so the gate is smoke, dark (§8.3's op o4,
//! `gate: smoke-dark`) — never a full run for a model that does not change.
//!
//! `serving-live`'s r12 (one pool `together`, chat-model-b) runs; r13 puts
//! chat-model-b on `readers` and `writers`. The refund desk is bound to
//! chat-model-b, whose row names `chat-live` under `served-by`. The models a
//! caller reaches are chat-model-b before and after, every precision the
//! checkpoint's: no `models-change`, no `compute-precision-changes` — a pool
//! the target adds is topology, not another model.
//!
//! Mutation, measured: counting a new pool's `pools.<p>.models` and
//! `pools.<p>.precision` diff paths as model and precision changes (no
//! `on_both` in `gate/facts.rs`) fails
//! `aggregated_to_disaggregated_with_one_model_is_smoke_dark` with a full
//! gate; leaving `topology-changes` out of the facts fails
//! `a_topology_change_of_exact_work_still_runs_the_smoke_subset`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/plan_live/mod.rs"]
mod plan_live;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::gate::{GateDecision, GateInput, GateNeed};
use plan_live::*;

/// r12 runs, its refund desk run passed; the refund desk binds chat-model-b,
/// served by chat-live.
fn decide_r12_to_r13(r13_edit: Option<(&str, &str)>) -> GateDecision {
    let root = root();
    let catalog = root.join("catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    let row = "        deployment: chat-b-pd\n";
    assert!(text.contains(row));
    std::fs::write(&catalog, text.replacen(row, "        deployment: chat-b-pd\n      - runtime: token-engine-b\n        deployment: chat-live\n", 1)).unwrap();
    std::fs::create_dir_all(root.join("bindings")).unwrap();
    std::fs::copy(support::repo().join("tests/trees/serving-gate/bindings/refund-desk.yaml"), root.join("bindings/refund-desk.yaml")).unwrap();
    let r12 = compile_as(&root, &r12_text());
    let observed = spare(&r12);
    {
        let cat = r12.checked.catalogue();
        let d12 = diff_of(&r12.rd, &r12.lock, &observed);
        let key = pact_control::gate::decide::key(&GateInput {
            cat: &cat,
            target: &r12.rd,
            lock: &r12.lock,
            diff: &d12,
            observed: &observed,
            restores: None,
        })
        .expect("the refund desk is bound");
        std::fs::create_dir_all(root.join("verdicts")).unwrap();
        std::fs::write(root.join("verdicts/r12.yaml"), gate_scene::verdict_yaml(&key, "full", true, &[("refund-desk", true, &[])])).unwrap();
    }
    let target = match r13_edit {
        Some((from, to)) => {
            assert!(r13_text().contains(from), "{from:?}");
            r13_text().replacen(from, to, 1)
        }
        None => r13_text(),
    };
    let r13 = compile_as(&root, &target);
    let diff = diff_of(&r13.rd, &r13.lock, &observed);
    let cat = r13.checked.catalogue();
    pact_control::gate::decide(&GateInput {
        cat: &cat,
        target: &r13.rd,
        lock: &r13.lock,
        diff: &diff,
        observed: &observed,
        restores: None,
    })
}

#[test]
fn aggregated_to_disaggregated_with_one_model_is_smoke_dark() {
    let d = decide_r12_to_r13(None);
    assert_eq!(d.reachable_before, d.reachable_after, "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.starts_with("topology-changes: ")), "{:?}", d.reasons);
    for fact in ["models-change", "compute-precision-changes"] {
        assert!(!d.reasons.iter().any(|r| r.starts_with(fact)), "{fact}: {:?}", d.reasons);
    }
    assert!(!d.reasons.iter().any(|r| r.starts_with("newly-bound-or-suite-changed")), "{:?}", d.reasons);
    assert_eq!((d.need, d.dark), (GateNeed::Smoke, true), "{:#}", d.to_json());
    let table = pact_control::gate::table::Table::compiled();
    let facts = [pact_control::gate::table::Fact::TopologyChanges].into();
    let (need, dark, _) = table.need(&facts);
    assert_eq!((need, dark), (GateNeed::Smoke, true), "the T row: smoke always, dark");
}

#[test]
fn a_topology_change_of_exact_work_still_runs_the_smoke_subset() {
    let table = pact_control::gate::table::Table::compiled();
    assert!(table.rows.iter().any(|r| r.when == pact_control::gate::table::Fact::TopologyChanges), "a row of spec/serving-gate.yaml");
    let d = decide_r12_to_r13(None);
    assert!(d.reasons.iter().any(|r| r.starts_with("topology-changes: ") && r.contains("smoke always")), "{:?}", d.reasons);
}
