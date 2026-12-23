//! An adapter change is a change of what answers, and no verb runs before
//! the gate its change needs (docs/102 §6.11, §8.2 "if … `models` change:
//! build → verify → gate (dark) → shift").
//!
//! `serving-agent`'s `assist` loads two adapters on `base-model-a`; the
//! refund desk is bound to `base-model-a`, and a passing verdict is filed for
//! the revision running.
//!
//! - Swapping which weights each adapter name loads (`support-tone` from
//!   `adapter-terms` to `adapter-tone`, `billing-terms` the other way) is
//!   `models-change`: a full gate, dark — never "counts or placement only".
//! - Under a dark gate no verb is called in place (a verb changes units that
//!   already serve): the pool is replaced, flagged
//!   `verb-under-a-dark-gate:together`, and no plan op is a verb.
//! - Under a gate that is not dark, the verb comes after the gate op.
//! - `dag::check` refuses a verb before its dark gate
//!   (`serving/a-verb-before-its-gate`).
//!
//! Mutation, measured: leaving `adapters.loaded` out of a pool's side
//! (`adapters_of` empty in `gate/sides.rs`) fails
//! `swapping_the_weights_an_adapter_name_loads_is_a_models_change`; calling
//! the verb under a dark gate (`dark` false in `verbs` of `change/plan.rs`)
//! fails `under_a_dark_gate_the_pool_is_replaced_not_called_in_place`;
//! pushing verbs right after the reserve whatever the gate fails
//! `under_a_gate_that_is_not_dark_the_verb_comes_after_it`.

#[path = "../../pact-control/tests/gate_scene/mod.rs"]
mod gate_scene;
#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use camino::Utf8PathBuf;
use pact_control::change::dag::{self, A_VERB_BEFORE_ITS_GATE};
use pact_control::change::plan::{Options, blank, plan_with};
use pact_control::change::{self, OpKind, Plan, PlanInput};
use pact_control::gate::{self, GateDecision, GateInput, GateNeed};
use pact_control::observed::Observed;
use pact_loader::serving::Checked;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use support::*;

const LOADED: &str = "        support-tone: {model: adapter-tone}\n        billing-terms: {model: adapter-terms}\n";
const SWAPPED: &str = "        support-tone: {model: adapter-terms}\n        billing-terms: {model: adapter-tone}\n";

struct Scene {
    checked: Checked,
    rd: ResolvedDeployment,
    lock: Lock,
    observed: Observed,
}

/// `assist` running with its adapters swapped, a passing verdict filed for
/// that revision, and the tree's own deployment as the target.
fn scene() -> Scene {
    let dir = fresh("adapter-gate");
    copy_tree(&repo().join("tests/trees/serving-agent"), &dir);
    std::fs::create_dir_all(dir.join("bindings")).unwrap();
    let binding = std::fs::read_to_string(repo().join("tests/trees/serving-gate/bindings/refund-desk.yaml"))
        .unwrap()
        .replace("chat-model-b", "base-model-a");
    std::fs::write(dir.join("bindings/refund-desk.yaml"), binding).unwrap();
    let root = Utf8PathBuf::from_path_buf(dir).unwrap();
    let file = root.join("deployments/assist/deployment.yaml");
    let target_text = std::fs::read_to_string(&file).unwrap();
    assert!(target_text.contains(LOADED), "the tree loads both adapters");
    std::fs::write(&file, target_text.replace(LOADED, SWAPPED)).unwrap();
    let c0 = checked(&root);
    assert!(!c0.diags.has_errors(), "{}", c0.diags.render());
    let (rd0, lock0) = compile(&c0, "assist");
    let mut observed = running(&rd0, &lock0, &[("gpu-80g", 4, 4)]);
    for u in &mut observed.slice.units {
        u.replicas = Some(1);
        u.ready = Some(1);
    }
    // A passing verdict of the revision running.
    let cat = c0.catalogue();
    let d0 = change::diff(&rd0, &lock0, &observed);
    let key = gate::decide::key(&GateInput {
        cat: &cat,
        target: &rd0,
        lock: &lock0,
        diff: &d0,
        observed: &observed,
        restores: None,
    })
    .expect("the refund desk is bound");
    let results: Vec<(&str, bool, &[&str])> = key.suites.keys().map(|w| (w.as_str(), true, &[][..])).collect();
    std::fs::create_dir_all(root.join("verdicts")).unwrap();
    std::fs::write(root.join("verdicts/running.yaml"), gate_scene::verdict_yaml(&key, "full", true, &results)).unwrap();
    std::fs::write(&file, &target_text).unwrap();
    let checked = checked(&root);
    assert!(!checked.diags.has_errors(), "{}", checked.diags.render());
    let (rd, lock) = compile(&checked, "assist");
    Scene { checked, rd, lock, observed }
}

impl Scene {
    fn decide(&self) -> GateDecision {
        let cat = self.checked.catalogue();
        let diff = change::diff(&self.rd, &self.lock, &self.observed);
        gate::decide(&GateInput {
            cat: &cat,
            target: &self.rd,
            lock: &self.lock,
            diff: &diff,
            observed: &self.observed,
            restores: None,
        })
    }

    fn plan(&self, gate: &GateDecision) -> Plan {
        let cat = self.checked.catalogue();
        let diff = change::diff(&self.rd, &self.lock, &self.observed);
        let renders = pact_render::RenderSet {
            deployment: "assist".into(),
            revision: String::new(),
            targets: Vec::new(),
        };
        // The verb kernel's own signature (foundation handover D10).
        #[allow(clippy::result_large_err)]
        let realise = |pool: &str, verb: &str| pact_control::agent::realise(&self.rd, pool, verb, &cat);
        plan_with(
            &PlanInput {
                target: &self.rd,
                lock: &self.lock,
                renders: &renders,
                observed: &self.observed,
                diff: &diff,
                gate,
            },
            &Options {
                realise: Some(&realise),
                ..Options::default()
            },
        )
    }
}

#[test]
fn swapping_the_weights_an_adapter_name_loads_is_a_models_change() {
    let s = scene();
    let d = s.decide();
    assert_eq!((d.need, d.dark), (GateNeed::Full, true), "{:#}", d.to_json());
    assert!(d.reasons.iter().any(|r| r.starts_with("models-change: ") && r.contains("support-tone")), "{:?}", d.reasons);
    assert!(!d.reasons.iter().any(|r| r.starts_with("counts-or-placement-only")), "{:?}", d.reasons);
}

#[test]
fn under_a_dark_gate_the_pool_is_replaced_not_called_in_place() {
    let s = scene();
    let d = s.decide();
    assert!(d.dark);
    let p = s.plan(&d);
    assert!(p.ops.iter().all(|o| o.op != OpKind::Verb), "{:#}", p.to_json());
    assert!(p.flags.iter().any(|f| f == "verb-under-a-dark-gate:together"), "{:?}", p.flags);
    assert!(p.flags.iter().any(|f| f == "unit-replacement-for:together"), "{:?}", p.flags);
}

#[test]
fn under_a_gate_that_is_not_dark_the_verb_comes_after_it() {
    let s = scene();
    let mut d = s.decide();
    d.dark = false;
    let p = s.plan(&d);
    let gate = p.ops.iter().position(|o| o.op == OpKind::Gate).unwrap_or_else(|| panic!("{:#}", p.to_json()));
    let verb = p.ops.iter().position(|o| o.op == OpKind::Verb).unwrap_or_else(|| panic!("{:#}", p.to_json()));
    assert!(gate < verb, "{:#}", p.to_json());
    assert!(dag::ancestors(&p.ops, verb).contains(&gate));
}

#[test]
fn a_verb_before_its_dark_gate_is_refused() {
    let s = scene();
    let d = s.decide();
    let mut p = s.plan(&d);
    let mut verb = blank(OpKind::Verb, &p.target.short);
    verb.id = "o99".to_string();
    verb.pools = vec!["together".to_string()];
    verb.after = vec![p.ops[0].id.clone()];
    p.ops.insert(1, verb);
    let refused = dag::check(&p);
    assert!(refused.iter().any(|r| r.rule == A_VERB_BEFORE_ITS_GATE), "{refused:?}");
}
