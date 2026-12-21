//! The eval gate's fixture (`tests/trees/serving-gate`) cannot drift from
//! what it stands for: its binding records `examples/refund-desk` as
//! `pact` reads it (workspace digest, suite digest, six cases, the bar, the
//! judge), and its r2 is `examples/serving`'s `chat-b-pd` with the one line
//! that holds the writers' weights in fp8.
//!
//! Mutation measured: editing any case of `examples/refund-desk/evals`, or
//! any line of `examples/serving/deployments/chat-b-pd`, fails this; so does
//! a digest copied by hand that is one digit off.

mod gate_scene;
mod support;

use gate_scene::*;
use pact_loader::serving::bindings::{bindings, judges_of, suite_fact, workspace_digest};

#[test]
fn the_binding_is_the_refund_desk_as_pact_reads_it() {
    let ws = refund_desk();
    let suite = suite_fact(&ws).expect("the refund desk has a suite");
    let dir = support::overlay(TREE, &[]);
    let checked = support::checked(&dir);
    assert!(!checked.diags.has_errors(), "{}", checked.diags.render());
    let b = bindings(&checked.catalogue());
    assert_eq!(b.len(), 1);
    let b = &b[0];
    assert_eq!(b.workspace, "refund-desk");
    // The refund desk's judge is a model `pact` ships, not a row of this
    // catalogue; `binding.judges` names either, so the binding records it.
    let judges = judges_of(&ws);
    assert!(!judges.is_empty(), "the refund desk's suite is graded by a judge");
    let want = format!(
        "digest: {}\nsuite: {} / {} cases / {:?}\njudges: {:?}",
        workspace_digest(&ws),
        suite.digest,
        suite.cases,
        suite.must_pass,
        judges
    );
    let have = format!(
        "digest: {}\nsuite: {} / {} cases / {:?}\njudges: {:?}",
        b.digest.clone().unwrap_or_default(),
        b.suite.as_ref().map(|s| s.digest.clone()).unwrap_or_default(),
        b.suite.as_ref().map_or(0, |s| s.cases),
        b.suite.as_ref().and_then(|s| s.must_pass.clone()),
        b.judges
    );
    assert_eq!(have, want, "{BINDING} must record examples/refund-desk as it is");
    assert_eq!(suite.cases, 6);
    let agents: Vec<&str> = b.binds.iter().map(|a| a.agent.as_str()).collect();
    let mut theirs: Vec<String> = ws.get("agents").and_then(pact_doc::Node::as_map).unwrap().keys().cloned().collect();
    theirs.sort();
    assert_eq!(agents, theirs.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(b.binds.iter().all(|a| a.model == "chat-model-b"));
}

#[test]
fn r2_is_the_worked_deployment_with_its_writers_in_fp8() {
    let repo = support::repo();
    let body = |p: &str| {
        let t = std::fs::read_to_string(repo.join(p)).unwrap();
        t.lines().skip_while(|l| l.starts_with('#')).map(|l| format!("{l}\n")).collect::<String>()
    };
    let worked = body("examples/serving/deployments/chat-b-pd/deployment.yaml");
    let r2 = body("tests/trees/serving-gate/deployments/chat-b-pd/deployment.yaml");
    assert_eq!(r2.replacen(FP8.1, "", 1), worked);
    assert!(r2.contains(FP8.1));
}
