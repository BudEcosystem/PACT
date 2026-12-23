//! The phase-5 fixture of docs/101 §11 ("an agent whose `answer-more-than-once`
//! loop runs as a served fork and passes the same suite") and docs/102 §14
//! row 5 ("`answer-more-than-once` served with the same suite and ceilings
//! tripping"): `tests/trees/serving-pushdown-desk`'s agent `solver` works a
//! question three times independently and settles; `tests/trees/serving-pushdown`
//! binds it with `served-as:` naming the `votes` deployment (served-vote@1)
//! under the rewrite `served-vote`.
//!
//! On both forms — the agent running its loop itself, and the loop served
//! as one forked request — the gate keys the same suite, and a bound set
//! that holds the served form (so a verdict of one form never vouches for
//! the other, and the served form is chosen only once a verdict of it
//! passes: docs/101 §7.4), and each of the agent's ceilings trips at the
//! same attempt: on the served form through the rewrite's meters and what
//! the walker reports for every attempt. Nothing runs: the usage is a
//! fixture's.
//!
//! Mutation, measured: `trips_lowered` reading every ceiling's meter as
//! reported (not held to the walk plan's per-attempt meters) fails
//! `without_per_attempt_usage_the_ceilings_no_longer_trip_alike`. The
//! binding's digests were measured the other way: written as zeros, both
//! `a_binding_is_the_desk_it_names` and
//! `the_gate_keys_the_same_suite_and_another_bound_set_on_the_served_form`
//! failed, naming the desk's digests.

mod serving_support;

use std::collections::BTreeMap;

use camino::Utf8PathBuf;
use pact_control::walker;
use pact_ir::ir::{Lowering, Obligation};
use pact_ir::pushdown::{self, AttemptUsage, Ceiling, Trip};
use pact_loader::serving::bindings;
use pact_loader::serving::{Checked, text_of};
use serving_support::*;

fn schema() -> pact_schema::Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    s
}

fn catalogue(root: &std::path::Path) -> Checked {
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(&Utf8PathBuf::from_path_buf(root.to_path_buf()).unwrap(), &schema(), &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// `from` in `file` of the copy at `root` becomes `to`.
fn edited_in(root: &str, file: &str, from: &str, to: &str) -> String {
    let p = std::path::Path::new(root).join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains(from), "{file} holds {from:?}");
    std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    root.to_string()
}

fn desk() -> pact_doc::Node {
    let ws = Utf8PathBuf::from_path_buf(tree("serving-pushdown-desk")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    pact_loader::Loader::new(ws.clone()).load(&ws, &mut d).unwrap_or_else(|| panic!("the desk does not load:\n{}", d.render()))
}

fn walk_of(c: &Checked, deployment: &str) -> walker::WalkPlan {
    let rd = pact_loader::serving::resolve::merged(&c.catalogue())
        .into_iter()
        .find(|m| m.name == deployment && !m.is_fixture)
        .map(|m| pact_loader::serving::resolved::resolve(&c.catalogue(), &m, None).unwrap_or_else(|d| panic!("{d:?}")))
        .unwrap();
    walker::plan::plan(&rd)
}

/// The served loop's lowering as the rewrite record says it: its meters and
/// origin map.
fn lowering(c: &Checked) -> Lowering {
    let r = c.merged.get("rewrites").and_then(|r| r.get("served-vote")).expect("rewrites/served-vote.yaml");
    let map = |key: &str| -> BTreeMap<String, String> {
        r.get(key)
            .and_then(pact_doc::Node::as_map)
            .into_iter()
            .flatten()
            .filter_map(|(k, e)| Some((k.clone(), text_of(&e.node)?)))
            .collect()
    };
    let mut l = Lowering::new("served", "solver-desk@ws#loops.three-tries.steps.attempt", vec!["votes#route".into()], Obligation::Approximate);
    l.meters = map("meters");
    l.origin = map("origin");
    l
}

/// Three attempts and a settle step, as a run record of the desk shows them.
fn usage() -> (Vec<AttemptUsage>, AttemptUsage) {
    let attempt = AttemptUsage {
        tokens_in: 1000,
        tokens_out: 1500,
        cost: Some(0.004),
        tool_calls: 0,
        seconds: Some(2.0),
    };
    let settle = AttemptUsage {
        tokens_in: 400,
        tokens_out: 100,
        cost: Some(0.001),
        tool_calls: 0,
        seconds: Some(1.0),
    };
    (vec![attempt.clone(), attempt.clone(), attempt], settle)
}

#[test]
fn a_binding_is_the_desk_it_names() {
    let c = catalogue(&tree("serving-pushdown"));
    let ws = desk();
    let b = bindings::bindings(&c.catalogue()).into_iter().find(|b| b.workspace == "solver-desk").expect("bindings/solver-desk.yaml");
    assert_eq!(b.digest.as_deref(), Some(bindings::workspace_digest(&ws).as_str()), "the binding's digest is the desk's");
    assert_eq!(b.suite, bindings::suite_fact(&ws), "the binding's suite is the desk's");
    let line = c.merged.get("bindings").and_then(|n| n.get("solver-desk")).and_then(|n| n.get("binds")).and_then(pact_doc::Node::as_list).unwrap()[0].clone();
    let served = line.get("served-as").expect("served-as");
    assert_eq!(served.get("workspace-digest").and_then(text_of), b.digest, "served-as was merged against the desk as it is");
    assert_eq!(served.get("deployment").and_then(text_of).as_deref(), Some("votes"));
    // The stage it names is the desk's forked loop stage, which calls no tool.
    let path = served.get("loop").and_then(text_of).unwrap();
    let stage = pact_loader::serving::at(&ws, &path).unwrap_or_else(|| panic!("{path} names no stage of the desk"));
    assert_eq!(stage.get("forks").and_then(text_of).as_deref(), Some("yes"));
    assert_eq!(pushdown::served_loop(&ws, "solver", &path), Vec::new());
}

/// The unserved copy of the pushdown tree: `served-as` taken off.
fn unserved() -> String {
    let unserved = edited(
        "serving-pushdown",
        "bindings/solver-desk.yaml",
        "    served-as:\n      loop: loops.three-tries.steps.attempt\n      workspace-digest: ",
        "    # served-as taken off\n    # workspace-digest: ",
    );
    edited_in(&unserved, "bindings/solver-desk.yaml", "      deployment: votes\n      rewrite: served-vote\n", "")
}

/// The key a run of `votes` is filed under in the catalogue at `root`, and
/// the revision it is of.
fn key_of(root: &std::path::Path) -> pact_control::gate::VerdictKey {
    let c = catalogue(root);
    let cat = c.catalogue();
    let m = pact_loader::serving::resolve::merged(&cat).into_iter().find(|m| m.name == "votes" && !m.is_fixture).unwrap();
    let lock = pact_loader::serving::lock::compute(&cat, &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap();
    let revision = pact_control::gate::key::revision(&rd.revision.spec, &lock.digest);
    let bound = bindings::bound(&cat, "votes");
    let records: Vec<&bindings::BindingRecord> = bound.iter().map(|b| &b.record).collect();
    pact_control::gate::key::compute(&cat, &revision, &records)
}

/// `pact_ir`'s choice at the served stage of `votes`, in the catalogue at
/// `root`, with the desk.
fn chosen(root: &std::path::Path) -> Option<usize> {
    let c = catalogue(root);
    let ws = desk();
    let m = pact_loader::serving::resolve::merged(&c.catalogue()).into_iter().find(|m| m.name == "votes" && !m.is_fixture).unwrap();
    let lock = pact_loader::serving::lock::compute(&c.catalogue(), &c.authored, &m, &pact_render::compiler_id());
    let rd = pact_loader::serving::resolved::resolve(&c.catalogue(), &m, None).unwrap();
    let mut inputs = pact_ir::build::Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    inputs.workspace = Some(pact_ir::build::WorkspaceInput {
        name: "solver-desk".into(),
        node: &ws,
        digest: pact_doc::canonical::digest(&ws),
        demands: pact_control::demand::derive(&ws, None, Some("solver")).unwrap_or_default(),
    });
    let ir = pact_ir::build::build(&inputs);
    ir.choices.iter().find(|c| c.at.contains("three-tries")).and_then(|c| c.chosen)
}

/// A verdict that passed under `key`, at the full gate, dark.
fn verdict(root: &std::path::Path, key: &pact_control::gate::VerdictKey) {
    std::fs::create_dir_all(root.join("verdicts")).unwrap();
    let suites: Vec<String> = key.suites.iter().map(|(w, d)| format!("{w}: \"{d}\"")).collect();
    std::fs::write(
        root.join("verdicts/votes-run.yaml"),
        format!(
            "key: {{revision: \"{}\", bound-set: \"{}\", suites: {{{}}}, judges: {{}}, digest: \"{}\"}}\ngate: full\ndark: yes\nresults:\n  solver-desk: {{passed: yes, cases-run: 2}}\n",
            key.revision,
            key.bound_set,
            suites.join(", "),
            key.digest
        ),
    )
    .unwrap();
}

/// docs/101 §7.4: a loop is lowered only when the evals pass on the lowered
/// form. The served alternative is chosen only once a passing verdict is
/// filed under the key whose bound set holds the served form; a verdict
/// taken while the agent ran its own loop vouches for nothing served.
/// Mutation, measured: choosing the served form whatever the verdicts say
/// (as the review found it) fails the first assertion; a bound set that
/// leaves `served-as` out fails the second.
#[test]
fn the_served_form_is_chosen_only_once_a_verdict_of_it_passes() {
    let root = fresh("served-verdict");
    copy_tree(&tree("serving-pushdown"), &root);
    assert_eq!(chosen(&root), Some(0), "no verdict: the agent runs its loop");
    let own_loop = key_of(std::path::Path::new(&unserved()));
    verdict(&root, &own_loop);
    assert_eq!(chosen(&root), Some(0), "a verdict of the agent's own loop does not vouch for the served form");
    let served = key_of(&root);
    assert_ne!(served.digest, own_loop.digest);
    verdict(&root, &served);
    assert_eq!(chosen(&root), Some(1), "a passing verdict of the served form: served");
}

/// Opting in to the served form keeps the suite and moves the bound set
/// (docs/101 §7.4: the served form must pass the evals itself), so a verdict
/// of one form is stale for the other.
#[test]
fn the_gate_keys_the_same_suite_and_another_bound_set_on_the_served_form() {
    let served = tree("serving-pushdown");
    let unserved = unserved();
    let mut keys = Vec::new();
    for root in [served, std::path::PathBuf::from(&unserved)] {
        let c = catalogue(&root);
        let cat = c.catalogue();
        let bound = bindings::bound(&cat, "votes");
        assert_eq!(bound.iter().map(|b| b.workspace()).collect::<Vec<_>>(), ["solver-desk"]);
        let records: Vec<&bindings::BindingRecord> = bound.iter().map(|b| &b.record).collect();
        let key = pact_control::gate::key::compute(&cat, "sha256:r@sha256:l", &records);
        keys.push((key.bound_set, key.suites));
    }
    assert_eq!(keys[0].1, keys[1].1, "opting in to the served form keeps the suite");
    assert_ne!(keys[0].0, keys[1].0, "and the served form is in the bound set: a verdict of one form never vouches for the other");
    assert_eq!(keys[0].1.get("solver-desk"), bindings::suite_fact(&desk()).map(|s| s.digest).as_ref());
}

#[test]
fn each_ceiling_trips_at_the_same_attempt_on_both_forms() {
    let c = catalogue(&tree("serving-pushdown"));
    let ws = desk();
    let ceilings = pushdown::ceilings(&ws, "solver");
    assert_eq!(
        ceilings.iter().map(|c| c.word.as_str()).collect::<Vec<_>>(),
        ["cost-per-request-under", "steps-at-most", "tokens-at-most"]
    );
    let walk = walk_of(&c, "votes");
    let l = lowering(&c);
    let (attempts, settle) = usage();
    let unlowered = pushdown::trips_unlowered(&ceilings, &attempts, Some(&settle));
    let lowered = pushdown::trips_lowered(&ceilings, &l, &walk, &attempts);
    assert_eq!(unlowered, lowered);
    let at = |t: &[Trip], w: &str| t.iter().find(|t| t.ceiling == w).and_then(|t| t.at_attempt);
    assert_eq!(at(&lowered, "tokens-at-most"), Some(2), "{lowered:?}");
    assert_eq!(at(&lowered, "cost-per-request-under"), Some(2), "{lowered:?}");
    assert_eq!(at(&lowered, "steps-at-most"), None, "{lowered:?}");
    // A step ceiling lower than the attempts trips at the same attempt too.
    let two = [Ceiling { word: "steps-at-most".into(), value: "2".into() }];
    assert_eq!(pushdown::trips_unlowered(&two, &attempts, Some(&settle)), pushdown::trips_lowered(&two, &l, &walk, &attempts));
    assert_eq!(pushdown::trips_lowered(&two, &l, &walk, &attempts)[0].at_attempt, Some(2));
}

#[test]
fn without_per_attempt_usage_the_ceilings_no_longer_trip_alike() {
    // served-vote with each attempt's completion billed by no step: the
    // walker no longer reports tokens (or cost) for every attempt.
    let path = repinned(&edited(
        "serving-pushdown",
        "packages/served-vote/1/package.yaml",
        "      - {from: attempt, to: extract, bills: completion}\n",
        "      - {from: attempt, to: extract, bills: none}\n",
    ));
    let c = catalogue(std::path::Path::new(&path));
    let ceilings = pushdown::ceilings(&desk(), "solver");
    let walk = walk_of(&c, "votes");
    let (attempts, settle) = usage();
    let lowered = pushdown::trips_lowered(&ceilings, &lowering(&c), &walk, &attempts);
    assert_ne!(pushdown::trips_unlowered(&ceilings, &attempts, Some(&settle)), lowered);
    assert!(lowered.iter().all(|t| t.at_attempt.is_none()), "{lowered:?}");
}
