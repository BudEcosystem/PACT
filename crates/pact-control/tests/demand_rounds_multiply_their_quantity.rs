//! A round (`route.rounds[]`) repeats its work up to `at-most` times in one
//! request, and each round adds its `counted-in` quantity again: against a
//! deployment, that quantity's load per request is the demand's, every
//! figure multiplied by `at-most` (docs/101 §5.1, §11 amendment). A round
//! that cannot be counted says why. And a demand's requirements are held to
//! what the deployment offers, reported, never refused.

mod support;

use pact_control::demand::derive::derive_all;
use pact_control::demand::{Demand, against, read_trace};
use support::*;

fn demand() -> Demand {
    let root = camino::Utf8PathBuf::from_path_buf(repo()).unwrap();
    let ws = root.join("examples/refund-desk");
    let mut d = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(ws.clone()).load(&ws, &mut d).unwrap();
    let file = root.join("tests/trees/serving-demand/refund-desk-run.json");
    let t = read_trace(&std::fs::read_to_string(&file).unwrap(), file.as_str()).unwrap();
    derive_all(&node, Some(&t), Some("refund-desk")).unwrap().remove(0).demand
}

const DEPLOYMENT: &str = "deployments/chat-sessions/deployment.yaml";
const ADMITS: &str = "  admits: {memory-under: 0.9}";

/// Mutation, measured: adding the round's quantity once instead of
/// multiplying it fails this; so does multiplying the tokens in instead of
/// the tokens a round writes out.
#[test]
fn a_round_multiplies_the_quantity_it_is_counted_in() {
    let dir = overlay("serving-demand", &[(DEPLOYMENT, ADMITS, "  admits: {memory-under: 0.9}\n  rounds:\n    - {work: write-answer, at-most: 3, counted-in: text-tokens}")]);
    let c = checked(&dir);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, _) = compile(&c, "chat-sessions");
    let mut d = demand();
    let not_counted = against::rounds(&mut d, &rd, &c.catalogue());
    assert!(not_counted.is_empty(), "{not_counted:?}");
    let r = d.rounds.get("write-answer.text-tokens").expect("the round is counted");
    let out = d.requests[0].output;
    assert_eq!((r.at_least, r.typical, r.p95, r.at_most), (out.at_least * 3.0, out.typical * 3.0, out.p95 * 3.0, out.at_most * 3.0));
    assert_eq!(r.at_least, 450.0);
}

/// Mutation, measured: counting a round that writes no `counted-in` as
/// text (a guess) fails this.
#[test]
fn a_round_that_says_no_quantity_is_not_counted() {
    let dir = overlay("serving-demand", &[(DEPLOYMENT, ADMITS, "  admits: {memory-under: 0.9}\n  rounds:\n    - {work: write-answer, at-most: 3}")]);
    let c = checked(&dir);
    let (rd, _) = compile(&c, "chat-sessions");
    let mut d = demand();
    let not_counted = against::rounds(&mut d, &rd, &c.catalogue());
    assert!(d.rounds.is_empty());
    assert_eq!(not_counted, ["write-answer: the round writes no `counted-in`"]);
}

/// Mutation, measured: taking the served window from the demand when the
/// row gives none (calling it enough) fails this.
#[test]
fn requirements_are_held_to_what_the_deployment_offers() {
    let c = example();
    let (rd, _) = compile(&c, "chat-b-pd");
    let offered = against::requirements(&demand(), &rd, &c.catalogue());
    assert_eq!(
        offered.get("tool-calling").map(String::as_str),
        Some("yes: not met: the engine lists json-calls, and 'writers' does not turn it on (`speaks.tool-calls`)"),
        "the pool that answers alone, and what it turns on: `pact publish` says `none` of it"
    );
    let (on, _) = compile(&c, "chat-a");
    assert_eq!(
        against::requirements(&demand(), &on, &c.catalogue()).get("tool-calling").map(String::as_str),
        Some("yes: met: 'together' reads calls with json-calls")
    );
    assert!(offered.get("context-at-least").unwrap().contains("unknown: the row of 'chat-model-b'"), "{offered:?}");
    assert_eq!(offered.get("images").map(String::as_str), Some("yes: unknown: the deployment's work is sized by text-tokens, and nothing says it reads images"));
}
