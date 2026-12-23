//! docs/102 §15 test 36 (§7.4 V14, V15; §5.4 (9)): when an agent's loop is
//! served as one forked request, every ceiling the agent writes keeps a
//! meter the served form reports for every attempt, and the origin label of
//! the agent's answers is carried by what answers on the served form.
//!
//! The served loop of `tests/trees/serving-pushdown-desk`, bound in
//! `tests/trees/serving-pushdown` to `votes` (served-vote@1) under
//! `rewrites/served-vote.yaml`: the lowering from the desk's loop stage is
//! held to V14 and V15 (`pact_ir::invariants::conservation`), its meters and
//! origin the rewrite's, its ceilings the desk's, its per-attempt meters
//! what the walker plans for the fork.
//!
//! Mutation, measured (the brief's: "drop per-attempt usage from
//! served-vote"): billing each attempt's completion on no step of the fork
//! (`bills: none` on `attempt -> extract` in the package) leaves the walker
//! reporting only `attempts` and `time`, and V15 refuses `tokens-at-most`
//! and `cost-per-request-under` — `dropping_per_attempt_usage_loses_two_meters`
//! holds that, and `the_served_loop_conserves_its_meters_and_origin` fails
//! on that tree.

mod serving_support;

use std::collections::BTreeMap;

use camino::Utf8PathBuf;
use pact_control::walker;
use pact_ir::invariants::conservation;
use pact_ir::ir::{A_METER_LOST_IN_LOWERING, AN_ORIGIN_LABEL_LOST_IN_LOWERING, Ir, Level, Obligation};
use pact_ir::pushdown;
use pact_ir::testing::IrBuilder;
use pact_loader::serving::{Checked, text_of};
use serde_json::json;
use serving_support::*;

const STAGE: &str = "solver-desk@ws#loops.three-tries.steps.attempt";

fn schema() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    pact_schema::from_doc::schema_from_yaml(&text, &mut d)
}

fn catalogue(root: &std::path::Path) -> Checked {
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(&Utf8PathBuf::from_path_buf(root.to_path_buf()).unwrap(), &schema(), &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn desk() -> pact_doc::Node {
    let ws = Utf8PathBuf::from_path_buf(tree("serving-pushdown-desk")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    pact_loader::Loader::new(ws.clone()).load(&ws, &mut d).unwrap_or_else(|| panic!("{}", d.render()))
}

fn rewrite_map(c: &Checked, key: &str) -> Vec<(String, String)> {
    c.merged
        .get("rewrites")
        .and_then(|r| r.get("served-vote"))
        .and_then(|r| r.get(key))
        .and_then(pact_doc::Node::as_map)
        .into_iter()
        .flatten()
        .filter_map(|(k, e)| Some((k.clone(), text_of(&e.node)?)))
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect()
}

/// The served loop's lowering, built from the fixture as the IR builder is
/// asked to build it (request S6-R3): the stage node holds the desk's
/// ceilings and the agent's `model` origin; the realising fork hyperedge
/// lists what the walker reports per attempt; the answering work carries
/// the label the rewrite maps `model` to.
fn served_ir(c: &Checked) -> Ir {
    let rd = pact_loader::serving::resolve::merged(&c.catalogue())
        .into_iter()
        .find(|m| m.name == "votes" && !m.is_fixture)
        .map(|m| pact_loader::serving::resolved::resolve(&c.catalogue(), &m, None).unwrap_or_else(|d| panic!("{d:?}")))
        .unwrap();
    let walk = walker::plan::plan(&rd);
    let ceilings = pushdown::ceilings(&desk(), "solver");
    let meters = rewrite_map(c, "meters");
    let origin = rewrite_map(c, "origin");
    let answered: Vec<&str> = origin.iter().map(|(_, to)| to.as_str()).collect();
    let fork = "votes#route/then/read-prompt->attempt";
    IrBuilder::new("votes")
        .node(STAGE, Level::L0, "flow.ask")
        .origin(STAGE, &["model"])
        .attr(STAGE, pushdown::CEILINGS_ATTR, pushdown::ceilings_attr(&ceilings))
        .node("votes#work/vote", Level::L3, "flow.ask")
        .origin("votes#work/vote", &answered)
        .control(fork, pact_ir::ir::Control::Fork, &[("from", &["votes#work/read-prompt"]), ("to", &["votes#work/attempt"])])
        .edge_attr(fork, pushdown::PER_ATTEMPT_ATTR, json!(pushdown::per_attempt(&walk)))
        .lower("served", STAGE, &[fork, "votes#work/vote"], Obligation::Approximate)
        .conserves(
            "served",
            &meters.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(),
            &origin.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(),
        )
        .build()
}

fn rules(ir: &Ir) -> BTreeMap<&'static str, usize> {
    let mut out = BTreeMap::new();
    for r in conservation::check(ir) {
        *out.entry(r.rule).or_insert(0) += 1;
    }
    out
}

#[test]
fn the_served_loop_conserves_its_meters_and_origin() {
    let c = catalogue(&tree("serving-pushdown"));
    let ir = served_ir(&c);
    assert_eq!(conservation::check(&ir), Vec::new());
    // Every ceiling the desk writes is a meter of the rewrite.
    let meters: Vec<String> = rewrite_map(&c, "meters").into_iter().map(|(k, _)| k).collect();
    for ceiling in pushdown::ceilings(&desk(), "solver") {
        assert!(meters.contains(&ceiling.word), "{} has no meter in rewrites/served-vote.yaml", ceiling.word);
    }
    // The meters the rewrite names are words the walker reports.
    for (_, meter) in rewrite_map(&c, "meters") {
        assert!(walker::fork::METERS.contains(&meter.as_str()), "{meter}");
    }
}

#[test]
fn dropping_per_attempt_usage_loses_two_meters() {
    let path = repinned(&edited(
        "serving-pushdown",
        "packages/served-vote/1/package.yaml",
        "      - {from: attempt, to: extract, bills: completion}\n",
        "      - {from: attempt, to: extract, bills: none}\n",
    ));
    let c = catalogue(std::path::Path::new(&path));
    let ir = served_ir(&c);
    let refused = conservation::check(&ir);
    assert_eq!(rules(&ir), BTreeMap::from([(A_METER_LOST_IN_LOWERING, 2)]), "{refused:?}");
    let facts: Vec<&str> = refused.iter().map(|r| r.fact.as_str()).collect();
    assert!(facts.iter().any(|f| f.contains("'tokens-at-most'")), "{facts:?}");
    assert!(facts.iter().any(|f| f.contains("'cost-per-request-under'")), "{facts:?}");
}

#[test]
fn a_ceiling_the_rewrite_has_no_meter_for_is_lost() {
    // The desk writes a tool-call ceiling; the served form counts no tool
    // call (a served stage calls none), and the rewrite names no meter.
    let c = catalogue(&tree("serving-pushdown"));
    let mut ir = served_ir(&c);
    let stage = ir.nodes.iter_mut().find(|n| n.id == STAGE).unwrap();
    stage.attrs.insert(pushdown::CEILINGS_ATTR.into(), json!({"tool-calls-at-most": "5", "tokens-at-most": "6000"}));
    assert_eq!(rules(&ir), BTreeMap::from([(A_METER_LOST_IN_LOWERING, 1)]));
}

#[test]
fn an_answer_that_does_not_carry_the_models_label_loses_its_origin() {
    let c = catalogue(&tree("serving-pushdown"));
    let mut ir = served_ir(&c);
    ir.nodes.iter_mut().find(|n| n.id == "votes#work/vote").unwrap().origin = vec!["operator".into()];
    assert_eq!(rules(&ir), BTreeMap::from([(AN_ORIGIN_LABEL_LOST_IN_LOWERING, 1)]));
}

/// The same, end to end: the IR `pact ir` builds of `votes` with the desk
/// and its binding holds a lowering from the desk's loop stage (S2's,
/// through `served-as`) that conserves meters and origin, the fork's
/// per-attempt meters laid on by `pushdown::annotate` (which the builder
/// calls itself once request S6-R4 lands).
#[test]
fn the_built_ir_lowers_the_served_loop_and_conserves_it() {
    let c = catalogue(&tree("serving-pushdown"));
    let ws = desk();
    let (rd, lock) = {
        let m = pact_loader::serving::resolve::merged(&c.catalogue()).into_iter().find(|m| m.name == "votes" && !m.is_fixture).unwrap();
        let lock = pact_loader::serving::lock::compute(&c.catalogue(), &c.authored, &m, &pact_render::compiler_id());
        (pact_loader::serving::resolved::resolve(&c.catalogue(), &m, None).unwrap(), lock)
    };
    let mut inputs = pact_ir::build::Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    inputs.workspace = Some(pact_ir::build::WorkspaceInput {
        name: "solver-desk".into(),
        node: &ws,
        digest: pact_doc::canonical::digest(&ws),
        demands: pact_control::demand::derive(&ws, None, Some("solver")).unwrap_or_default(),
    });
    let mut ir = pact_ir::build::build(&inputs);
    // What the builder is to do itself once request S6-R4 lands; laying it
    // on twice changes nothing.
    pushdown::annotate(&mut ir, &rd);
    let served: Vec<_> = ir.lowerings.iter().filter(|l| ir.node(&l.from).is_some_and(|n| n.level == Level::L0 && n.id.contains("three-tries"))).collect();
    assert_eq!(served.len(), 1, "{:?}", ir.lowerings);
    let l = served[0].clone();
    assert_eq!(l.meters.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>(), rewrite_map(&c, "meters"));
    assert_eq!(conservation::meters(&ir, &l), Vec::new());
    assert_eq!(conservation::origin(&ir, &l), Vec::new());
    // Not by default: without what the fork reports for every attempt, the
    // desk's three ceilings are lost.
    for h in &mut ir.hyperedges {
        h.attrs.remove(pushdown::PER_ATTEMPT_ATTR);
    }
    assert_eq!(conservation::meters(&ir, &l).len(), 3, "{:?}", conservation::meters(&ir, &l));
}
