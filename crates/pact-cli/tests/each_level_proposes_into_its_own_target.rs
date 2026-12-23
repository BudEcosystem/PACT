//! Each level proposes into its own target (docs/102 §7.5's last table,
//! `spec/serving-ir.yaml` `proposal-targets:`): an L0 or L1 proposal — a
//! binding (the pushdown opt-in, D2) or a workspace patch — is merged by
//! the agent's owner; an L2 or L3 one is a catalogue revision, auto-accepted
//! only for tuned and free fields and otherwise its field's owner's; an L4
//! to L6 one, a settings or record patch, is the platform team's. `accept`
//! never lands a binding, workspace or record patch on its own.
//!
//! Mutation, measured: reading the target by level alone (an L2 record patch
//! then reads the L2 row: its field's owner, not the platform team) fails
//! this test.

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::ir::Level;
use pact_ir::optimise::{self, Ledger, MergedBy, Objective, Outcome};
use pact_ir::rewrite::Into;
use serde_json::json;

#[test]
fn each_level_is_merged_by_its_owner() {
    let f = fixture("levels");
    let c = checked(&f.utf8());
    let base_ir = ir(&c);
    let cases = [
        (Level::L0, Into::Binding, "refund-desk", json!({"served-as": {"loop": "answer"}}), MergedBy::AgentOwner { workspace: "refund-desk".into() }),
        (Level::L1, Into::Workspace, "refund-desk", json!({"agents": {"refund-desk": {"instructions": "x"}}}), MergedBy::AgentOwner { workspace: "refund-desk".into() }),
        (Level::L2, Into::Deployment, DEPLOYMENT, json!({"promises": {"per-word-under": "40ms"}}), MergedBy::FieldOwner { paths: vec!["promises.per-word-under".into()] }),
        (Level::L3, Into::Deployment, DEPLOYMENT, json!({"pools": {"together": {"models": ["chat-model-b"]}}}), MergedBy::FieldOwner { paths: vec!["pools.together.models".into()] }),
        (Level::L3, Into::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-most": 6}}}}), MergedBy::Auto),
        (Level::L4, Into::Record, "scorers/load", json!({"description": "x"}), MergedBy::PlatformTeam),
        // No row is L2 and a record: a record is the platform team's.
        (Level::L2, Into::Record, "scorers/load", json!({"description": "z"}), MergedBy::PlatformTeam),
        (Level::L5, Into::Deployment, DEPLOYMENT, json!({"pools": {"together": {"unit": {"parallel": {"tp": 2}}}}}), MergedBy::PlatformTeam),
        (Level::L6, Into::Record, "scorers/load", json!({"description": "y"}), MergedBy::PlatformTeam),
    ];
    for (i, (level, into, target, body, by)) in cases.into_iter().enumerate() {
        let cand = candidate(&format!("case-{i}"), level, into, target, body);
        let props = optimise::propose(&base_ir, &c.catalogue(), &[cand], &Objective::default(), &Ledger::default(), 0);
        assert_eq!(props.len(), 1, "case {i}");
        let p = &props[0];
        assert_eq!(p.level, level);
        assert_eq!(p.merged_by, by, "case {i}: {:#}", p.to_json());
        assert_eq!(p.auto_accept, by == MergedBy::Auto, "case {i}");
        if matches!(into, Into::Binding | Into::Workspace | Into::Record) {
            match optimise::accept(p, &base_ir.key, &evidence(&c), &Ledger::default(), 0) {
                Outcome::NeedsOwner { merged_by, .. } => assert_eq!(merged_by, by, "case {i}"),
                other => panic!("case {i}: {:#}", other.to_json()),
            }
        }
    }
    assert_eq!(optimise::target_of(Level::L1, Into::Binding), MergedBy::AgentOwner { workspace: String::new() });
    assert_eq!(optimise::target_of(Level::L4, Into::Record), MergedBy::PlatformTeam);
}
