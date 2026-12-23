//! L1 calls and a served loop whose workspace moved (docs/102 §7.1 row L1,
//! §5.4 (9); docs/101 §5.1; plan §4.2, §5), built through
//! `pact_ir::build::build` from `tests/trees/serving-ir-agent` and its desk.
//!
//! What needs the lower levels (the route, the keeps, the fork) is held by
//! the unit tests of `build::upper` and, end to end, by `pact ir`'s tests in
//! `crates/pact-cli/tests` once the IR core is in.
//!
//! Owner: slice S2 of phases 5-6.

mod support;

use pact_ir::build::{Inputs, build};
use pact_ir::ir::{A_REFERENCE_WHOSE_WORKSPACE_MOVED, Ir, Level, Obligation, Status};

const TREE: &str = "tests/trees/serving-ir-agent";

fn ir(trace: bool) -> (Ir, Vec<pact_control::demand::Demand>, String) {
    let c = support::checked(&support::utf8(support::repo().join(TREE)));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, lock) = support::compile(&c, "tries-a");
    let ws = support::workspace(&format!("{TREE}/desk"));
    let demands = if trace {
        support::demands(&ws, &format!("{TREE}/desk-run.json"), None)
    } else {
        pact_control::demand::derive(&ws, None, None).unwrap()
    };
    let input = support::workspace_input("desk", &ws, demands.clone());
    let digest = input.digest.clone();
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    inputs.workspace = Some(input);
    (build(&inputs), demands, digest)
}

/// Mutation measured: a call keyed by its agent alone (not its model), a
/// call's request shapes dropped from its attributes, or no L0 → L1
/// lowering when reuse is unknown, fails this.
#[test]
fn one_call_per_demand_derived_from_the_trace() {
    let (ir, demands, _) = ir(true);
    let calls = ir.at_level(Level::L1);
    assert_eq!(calls.len(), demands.len());
    assert_eq!(calls.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["desk@ws#call/helper/text-model-b", "desk@ws#call/solver/text-model-a"]);
    for d in &demands {
        let agent = d.agent.as_deref().unwrap();
        let id = format!("desk@ws#call/{agent}/{}", d.model);
        let n = ir.node(&id).unwrap();
        assert_eq!((n.status, n.namespace.as_str()), (Status::Derived, "agent"));
        let json = d.to_json();
        for key in ["requests", "turns", "reuse", "rounds", "requirements", "promises", "totals"] {
            assert_eq!(n.attrs.get(key), json.get(key), "{id} {key} is the demand's");
        }
        assert_eq!(n.attrs["tools"], serde_json::json!(["records"]));
        assert_eq!(n.attrs["media"], serde_json::json!(["text-tokens"]));
        let into = ir.realising(&id);
        assert_eq!(into.len(), 1);
        assert_eq!(into[0].from, format!("desk@ws#agents.{agent}"));
        assert_eq!(into[0].obligation, Obligation::Exact);
    }
    let solver = ir.realising("desk@ws#call/solver/text-model-a")[0];
    assert_eq!(
        solver.meters.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(),
        [("steps-at-most", "attempts"), ("tokens-at-most", "tokens"), ("tool-calls-at-most", "tool-calls")]
    );
    assert_eq!(ir.node("desk@ws#call/solver/text-model-a").unwrap().attrs["reuse"]["typical"], serde_json::json!(2100.0));
}

/// Mutation measured: lowering a call whose model row names another
/// deployment fails this.
#[test]
fn a_call_this_deployment_does_not_serve_is_said_and_not_lowered() {
    let (ir, _, _) = ir(true);
    assert!(ir.realised_by("desk@ws#call/helper/text-model-b").is_empty());
    assert!(
        ir.notes.iter().any(|n| n.starts_with("a call this deployment does not serve: 'helper' asks 'text-model-b'") && n.contains("plain-b")),
        "{:?}",
        ir.notes
    );
    assert_eq!(ir.node("desk@ws#call/helper/text-model-b").unwrap().attrs["served-by"], serde_json::json!(["plain-b"]));
}

/// Mutation measured: not comparing the binding's `workspace-digest` with
/// the workspace's digest fails this.
#[test]
fn a_served_loop_whose_workspace_moved_is_refused_and_not_lowered() {
    let (ir, _, digest) = ir(false);
    let moved: Vec<_> = ir.refusals.iter().filter(|r| r.rule == A_REFERENCE_WHOSE_WORKSPACE_MOVED).collect();
    assert_eq!(moved.len(), 1, "{:?}", ir.refusals);
    let stale = "sha256:3b0c7a0e9d55f1f2c4e7a8b6d1e0f9a2c3b4d5e6f7a8b9c0d1e2f3a4b5c6d7e8";
    assert!(moved[0].wanted.contains(stale) && moved[0].available.contains(&digest), "{} / {}", moved[0].wanted, moved[0].available);
    assert!(moved[0].fact.contains(stale) && moved[0].fact.contains(&digest));
    assert_eq!(moved[0].at.as_deref(), Some("bindings/desk.yaml"));
    let stage = "desk@ws#loops.three-tries.steps.attempt";
    assert!(ir.realised_by(stage).is_empty(), "the agent runs its own loop");
    let choice = ir.choice(&format!("{stage}/served-as")).unwrap();
    assert_eq!(choice.chosen, Some(0));
    assert!(!choice.alternatives[1].legal);
}

/// Mutation measured: the L0 → L1 lowering skipped when reuse is unknown
/// (no trace), or a call keyed by its agent alone, fails this.
#[test]
fn without_a_trace_the_calls_are_still_made_and_reuse_is_unknown() {
    let (ir, _, _) = ir(false);
    let call = ir.node("desk@ws#call/solver/text-model-a").unwrap();
    assert!(call.attrs["reuse"].is_null());
    assert_eq!(ir.realising(&call.id).len(), 1);
    for h in ir.hyperedges.iter().filter(|h| h.kind == pact_ir::ir::EdgeKind::SharesPrefix) {
        assert_ne!(h.attrs["stability"], serde_json::json!("stable"));
    }
}
