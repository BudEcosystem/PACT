//! docs/102 §15 test 38 (phases 5-6, slice S4): auto-accept touches only
//! `tuned` and `free` fields. A proposal that writes `models` (decided by
//! nobody) is never auto-accepted: its field's owner merges it, and
//! `--accept` says so, naming the path; a tuned value inside its range is
//! auto-accepted and lands; a tuned value outside its range is not.
//!
//! Mutation, measured: auto-accepting every deployment patch at a level
//! whose row says `tuned-and-free` (dropping the decided check in
//! `propose`) fails this test (`another-model` comes out `auto-accept:
//! true`); so does dropping the same check in `accept` (the forged
//! proposal lands).

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::ir::Level;
use pact_ir::optimise::{self, Ledger, MergedBy, Objective, Outcome};
use pact_ir::rewrite::Into;
use serde_json::json;

#[test]
fn a_change_to_models_goes_to_its_owner() {
    let f = fixture("auto");
    let out = proposals(&f, &[]);
    let models = proposal(&out, "another-model");
    assert_eq!(models["auto-accept"], false, "{models:#}");
    assert_eq!(models["merged-by"], json!({"by": "field-owner", "paths": ["pools.together.models"]}));
    assert_eq!(models["evaluation"]["gate"], "full", "a models change runs the full suite");
    assert_eq!(models["evaluation"]["dark"], true);
    for tuned in ["raise-the-ceiling", "keep-a-floor", "bigger-batches"] {
        let p = proposal(&out, tuned);
        assert_eq!(p["auto-accept"], true, "{p:#}");
        assert_eq!(p["merged-by"]["by"], "auto");
    }

    let (dep, obs) = (f.dep(), f.obs());
    let run = propose(&[&dep, "--observed", &obs, "--accept", models["id"].as_str().unwrap(), "--head", &key_text(&models["base"]), "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let o = &run.json()["outcome"];
    assert_eq!(o["outcome"], "needs-owner", "{o:#}");
    assert_eq!(o["paths"], json!(["pools.together.models"]));
}

#[test]
fn a_tuned_value_outside_its_range_or_a_forged_flag_is_not_auto_accepted() {
    let f = fixture("auto-lib");
    let c = checked(&f.utf8());
    let base_ir = ir(&c);
    let far = candidate("raise-the-ceiling", Level::L3, Into::Deployment, DEPLOYMENT, json!({"replicas": {"pools": {"together": {"at-most": 64}}}}));
    let models = candidate("another-model", Level::L3, Into::Deployment, DEPLOYMENT, json!({"pools": {"together": {"models": ["chat-model-b"]}}}));
    let props = optimise::propose(&base_ir, &c.catalogue(), &[far, models], &Objective::default(), &Ledger::default(), 0);
    assert_eq!(props.len(), 2);
    for p in &props {
        assert!(!p.auto_accept, "{:#}", p.to_json());
        let mut forged = p.clone();
        forged.auto_accept = true;
        forged.merged_by = MergedBy::Auto;
        match optimise::accept(&forged, &base_ir.key, &evidence(&c), &Ledger::default(), 0) {
            Outcome::NeedsOwner { merged_by, paths } => {
                assert_eq!(merged_by, MergedBy::FieldOwner { paths: paths.clone() });
                assert_eq!(paths, optimise::paths(&p.patch));
            }
            other => panic!("{:#}", other.to_json()),
        }
    }
}
