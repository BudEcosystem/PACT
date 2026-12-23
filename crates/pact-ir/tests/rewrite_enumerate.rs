//! `pact_ir::rewrite::enumerate` against hand-built IRs (plan §4.3), over
//! `examples/serving` with `tests/trees/serving-rewrites` laid over it.
//!
//! The IRs are built with `pact_ir::testing::IrBuilder`, so these tests do
//! not wait for the IR builder: a node is named as the builder names it
//! (`<d>#work/<w>`, op `flow.ask`, the work's kind, level L3) and the pool it
//! runs on is read from the catalogue's deployment.

mod support;

use pact_control::observed::MetricSample;
use pact_ir::ir::{Ir, Level};
use pact_ir::rewrite::{Candidate, Verdict, enumerate};
use pact_ir::testing::IrBuilder;
use serde_json::json;

const ASK: &str = "flow.ask";
const LOCK: &str = "sha256:abcdef0123456789000000000000000000000000000000000000000000000000";
const REVISION: &str = "abcdef012345";

/// The IR of one decode work of `deployment` (and, for good measure, its
/// prefill work), locked.
fn decode_ir(deployment: &str) -> Ir {
    IrBuilder::new(deployment)
        .key(pact_ir::testing::TEST_SPEC, Some(LOCK))
        .node(&format!("{deployment}#work/write-answer"), Level::L3, ASK)
        .kind(&format!("{deployment}#work/write-answer"), "decode")
        .node(&format!("{deployment}#work/read-prompt"), Level::L3, ASK)
        .kind(&format!("{deployment}#work/read-prompt"), "prefill")
        .build()
}

fn sample(name: &str, at: &str, over: &str, value: Option<f64>, revision: Option<&str>) -> MetricSample {
    MetricSample {
        name: name.to_string(),
        statistic: "percentile".to_string(),
        at: Some(at.to_string()),
        over: Some(over.to_string()),
        value,
        samples: 1000,
        revision: revision.map(str::to_string),
    }
}

fn of<'a>(found: &'a [Candidate], rewrite: &str) -> Vec<&'a Candidate> {
    found.iter().filter(|c| c.rewrite == rewrite).collect()
}

/// decode-to-wide-ep on moe-narrow: one candidate, its names bound to the
/// match and its patch instantiated with them, nothing computed.
///
/// Mutation, measured: binding `matched.pool` to the work's name fails the
/// patch assertion; reading `width` as text (`"8"`) fails it too; dropping
/// the `deployment.uses present: no` read (a fact held `present: no` read as
/// unknown) gives no candidate.
#[test]
fn a_rewrite_binds_its_names_and_instantiates_its_patch() {
    let c = support::checked(&support::overlay("serving-rewrites", &[]));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let ir = decode_ir("moe-narrow");
    let found = enumerate(&ir, &c.catalogue(), &[sample("batch-size", "p50", "1h", Some(200.0), Some(REVISION))]);
    let wide = of(&found, "decode-to-wide-ep");
    assert_eq!(wide.len(), 1, "{found:#?}");
    let w = wide[0];
    assert_eq!(w.id, "decode-to-wide-ep@moe-narrow#work/write-answer");
    assert_eq!(w.level, Level::L3);
    assert_eq!(json!(w.bindings), json!({"pool": "writers", "work": "write-answer", "width": 8}));
    assert!(w.conditions.iter().all(|(_, v)| *v == Verdict::Holds));
    assert_eq!(w.conditions.len(), 4);
    assert_eq!(w.patch.target, "moe-narrow");
    assert_eq!(
        w.patch.body,
        json!({
            "uses": [{"package": "wide-ep", "version": 1,
                      "digest": "sha256:fb81139754ef18216c4acdb77c4c997eb0d12e0e68121a8c9cc150c3ab07b9a8",
                      "roles": {"experts": "writers", "generating": "write-answer"}}],
            "work": {"write-answer": {"kind": null, "hands-on-every": null}},
            "pools": {"writers": {"can-run": null, "runs": null, "unit": {"parallel": {"tp": null, "dp": 8, "ep": 8}}}}
        })
    );
    assert!(w.patch.digest.starts_with("sha256:"));
    // moe-narrow's writers capture graphs already: capture-graphs finds nothing.
    assert!(of(&found, "capture-graphs").is_empty(), "{found:#?}");
}

/// A node that is not the op, not the kind, or not the level is not matched;
/// a pool whose facts do not hold is not either.
///
/// Mutation, measured: ignoring `matches.kind` matches read-prompt and fails
/// the first assertion; ignoring `pool-has` gives chat-a (whose engine lists
/// no graph capture) a capture-graphs candidate and fails the last.
#[test]
fn only_what_the_match_names_is_matched() {
    let c = support::checked(&support::overlay("serving-rewrites", &[]));
    let metrics = [sample("batch-size", "p50", "1h", Some(200.0), Some(REVISION)), sample("batch-size", "p95", "1h", Some(8.0), Some(REVISION))];
    let found = enumerate(&decode_ir("moe-narrow"), &c.catalogue(), &metrics);
    assert!(found.iter().all(|f| f.node.ends_with("write-answer")), "{found:#?}");
    // The decode work at another level, or with another op, is no match.
    let other = IrBuilder::new("moe-narrow")
        .key(pact_ir::testing::TEST_SPEC, Some(LOCK))
        .node("moe-narrow#work/write-answer", Level::L2, ASK)
        .kind("moe-narrow#work/write-answer", "decode")
        .node("moe-narrow#pool/writers", Level::L3, "actor.pool")
        .kind("moe-narrow#pool/writers", "decode")
        .build();
    assert!(enumerate(&other, &c.catalogue(), &metrics).is_empty());
    // chat-model-b routes to no experts: decode-to-wide-ep's pool-has fails;
    // chat-b-pd's writers capture no graphs and their batches are small.
    let chat = enumerate(&decode_ir("chat-b-pd"), &c.catalogue(), &metrics);
    assert!(of(&chat, "decode-to-wide-ep").is_empty(), "{chat:#?}");
    let graphs = of(&chat, "capture-graphs");
    assert_eq!(graphs.len(), 1, "{chat:#?}");
    assert_eq!(graphs[0].patch.body, json!({"pools": {"writers": {"settings": {"compile.graphs": "piecewise"}}}}));
    // chat-a's pool captures no graphs and its batches are small, but its
    // engine cannot capture them: pool-has alone keeps it out.
    let a = enumerate(&decode_ir("chat-a"), &c.catalogue(), &metrics);
    assert!(of(&a, "capture-graphs").is_empty(), "{a:#?}");
}

/// The same inputs give the same candidates, in id order, byte for byte —
/// whatever order the IR holds its nodes in.
///
/// Mutation, measured: dropping the final sort of the candidates (so they
/// come in the order of the records, then of the IR's nodes) fails the order
/// assertion on the IR whose nodes are reversed.
#[test]
fn candidates_are_sorted_by_id_and_the_same_every_time() {
    let c = support::overlay(
        "serving-rewrites",
        &[("deployments/moe-narrow/deployment.yaml", "    settings: {compile.graphs: full-decode-only}\n", "")],
    );
    let c = support::checked(&c);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let metrics = [sample("batch-size", "p50", "1h", Some(200.0), Some(REVISION)), sample("batch-size", "p95", "1h", Some(8.0), Some(REVISION))];
    // A decode node under the readers' pool as well as the decode work: both
    // run on a pool that captures no graphs and keeps every expert on every
    // device, so each rewrite matches each.
    let mut ir = IrBuilder::new("moe-narrow")
        .key(pact_ir::testing::TEST_SPEC, Some(LOCK))
        .node("moe-narrow#work/write-answer", Level::L3, ASK)
        .kind("moe-narrow#work/write-answer", "decode")
        .node("moe-narrow#pool/readers/step", Level::L3, ASK)
        .kind("moe-narrow#pool/readers/step", "decode")
        .build();
    let a = enumerate(&ir, &c.catalogue(), &metrics);
    ir.nodes.reverse();
    let b = enumerate(&ir, &c.catalogue(), &metrics);
    let ids: Vec<&str> = b.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "capture-graphs@moe-narrow#pool/readers/step",
            "capture-graphs@moe-narrow#work/write-answer",
            "decode-to-wide-ep@moe-narrow#pool/readers/step",
            "decode-to-wide-ep@moe-narrow#work/write-answer"
        ]
    );
    let text = |v: &[Candidate]| serde_json::to_string(&v.iter().map(Candidate::to_json).collect::<Vec<_>>()).unwrap();
    assert_eq!(text(&a), text(&b));
}
