//! **A rewrite that matches nothing proposes nothing** (plan §5: "enumerate
//! gives no candidate; `pact propose` says nothing to propose and exits 0").
//!
//! moe-pd already uses wide-ep@1 and already captures graphs: the worked
//! catalogue's two rewrites match its decode work and every measured value
//! they read is there, and still no fact condition holds, so there is no
//! candidate — a rewrite that has been applied does not apply again. A
//! rewrite of a kind no work has gives nothing on any worked deployment.

mod serving_support;

use camino::Utf8PathBuf;
use pact_control::observed::MetricSample;
use pact_ir::build::{Inputs, build};
use pact_ir::ir::Level;
use pact_ir::rewrite::enumerate;
use pact_ir::testing::IrBuilder;
use serving_support::{copy_tree, example, fresh, propose, repo};

const LOCK: &str = "sha256:0123456789ab0000000000000000000000000000000000000000000000000000";

fn loaded(root: &Utf8PathBuf) -> pact_loader::serving::Checked {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// Every measured value either worked rewrite reads, on moe-pd's revision.
fn every_load() -> Vec<MetricSample> {
    ["p50", "p95"]
        .iter()
        .zip([200.0, 8.0])
        .map(|(at, value)| MetricSample {
            name: "batch-size".to_string(),
            statistic: "percentile".to_string(),
            at: Some((*at).to_string()),
            over: Some("1h".to_string()),
            value: Some(value),
            samples: 5000,
            revision: Some("0123456789ab".to_string()),
        })
        .collect()
}

/// moe-pd's decode work, every load the rewrites read: no candidate.
///
/// Mutation, measured: reading `present: no` as holding whatever the fact
/// gives decode-to-wide-ep a candidate on moe-pd and fails this test.
#[test]
fn a_rewrite_already_applied_matches_nothing() {
    let c = loaded(&Utf8PathBuf::from_path_buf(example()).unwrap());
    let ir = IrBuilder::new("moe-pd")
        .key(pact_ir::testing::TEST_SPEC, Some(LOCK))
        .node("moe-pd#work/write-answer", Level::L3, "flow.ask")
        .kind("moe-pd#work/write-answer", "decode")
        .node("moe-pd#work/read-prompt", Level::L3, "flow.ask")
        .kind("moe-pd#work/read-prompt", "prefill")
        .build();
    let found = enumerate(&ir, &c.catalogue(), &every_load());
    assert!(found.is_empty(), "{found:#?}");
}

/// A rewrite of a kind no work has: nothing on the IR of any worked
/// deployment, whatever the load. (On the builder's IR: meaningful once the
/// IR builder makes work nodes — passes after integration with S1.)
///
/// Mutation, measured (with hand-built IRs): ignoring `matches.kind` gives a
/// candidate on every decode work.
#[test]
fn a_rewrite_of_a_kind_no_work_has_matches_nothing_anywhere() {
    let dst = fresh("matches-nothing");
    copy_tree(&example(), &dst);
    std::fs::write(
        dst.join("rewrites/no-such-kind.yaml"),
        "description: Nothing is this kind.\n\
         matches: {node: flow.ask, kind: no-such-kind}\n\
         binds: {pool: matched.pool}\n\
         applies-when:\n  - {fact: unit.devices-per-pod, present: yes}\n\
         produces: {into: deployment, patch: {pools: {\"bind:pool\": {settings: {compile.graphs: piecewise}}}}}\n",
    )
    .unwrap();
    let c = loaded(&Utf8PathBuf::from_path_buf(dst).unwrap());
    let cat = c.catalogue();
    let names: Vec<String> = cat.deployments().unwrap().keys().cloned().collect();
    assert!(names.len() >= 10);
    for name in names {
        let m = pact_loader::serving::resolve::merged(&cat).into_iter().find(|m| m.name == name).unwrap();
        let rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap_or_else(|d| panic!("{name}: {d:?}"));
        let ir = build(&Inputs::new(cat, &rd));
        let found = enumerate(&ir, &cat, &every_load());
        assert!(found.iter().all(|x| x.rewrite != "no-such-kind"), "{name}: {found:#?}");
        // The hand-built IR of the same deployment's works, every kind.
        let mut b = IrBuilder::new(&name);
        for (w, entry) in m.node.get("work").and_then(pact_doc::Node::as_map).into_iter().flatten() {
            let id = format!("{name}#work/{w}");
            b = b.node(&id, Level::L3, "flow.ask");
            if let Some(kind) = entry.node.get("kind").and_then(pact_doc::Node::as_str) {
                b = b.kind(&id, kind);
            }
        }
        let found = enumerate(&b.build(), &cat, &every_load());
        assert!(found.iter().all(|x| x.rewrite != "no-such-kind"), "{name}: {found:#?}");
    }
}

/// `pact propose` on a deployment nothing matches says there is nothing to
/// propose and exits 0.
///
/// Not mutation-measured by S3: it holds S4's command (`pact propose`) to
/// plan §5's outcome, over S3's records and matcher.
#[test]
fn pact_propose_says_nothing_to_propose_and_exits_0() {
    let run = propose(example().join("deployments/moe-pd"), &[]);
    assert_eq!(run.count("cli/not-built-yet"), 0, "{}\n{}", run.stdout, run.stderr);
    assert_eq!(run.code, 0, "{}\n{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("nothing to propose"), "{}", run.stdout);
}
