//! **An IR-only rewrite is refused** (docs/102 §7.5: "`produces` is always a
//! spec patch … An IR-only rewrite is inadmissible, because nothing could
//! roll it back or explain it"; plan §5).
//!
//! A rewrite whose `produces` holds no patch, or an empty one, would change
//! only the optimiser's graph. `pact check` refuses it
//! (`serving/an-ir-only-rewrite`), `pact_ir::rewrite::records` leaves it out
//! with that refusal, and `enumerate` never sees it: the same record with a
//! patch is matched on the same IR, so it is the missing patch, not the
//! match, that keeps it out.

mod serving_support;

use camino::Utf8PathBuf;
use pact_control::observed::MetricSample;
use pact_ir::ir::Level;
use pact_ir::rewrite::{enumerate, records};
use pact_ir::testing::IrBuilder;
use serving_support::{assert_refused, check, copy_tree, example, fresh, repo};

const RULE: &str = "serving/an-ir-only-rewrite";

/// A rewrite that matches moe-pd's decode work, with `produces` as given.
fn record(produces: &str) -> String {
    format!(
        "description: Spread the experts again.\n\
         matches: {{node: flow.ask, kind: decode, pool-has: {{model.routed-experts: present}}}}\n\
         binds: {{pool: matched.pool}}\n\
         applies-when:\n  - {{fact: model.routed-experts, more-than: \"8\"}}\n\
         {produces}"
    )
}

fn catalogue_with(text: &str) -> Utf8PathBuf {
    let dst = fresh("ir-only");
    copy_tree(&example(), &dst);
    std::fs::create_dir_all(dst.join("rewrites")).unwrap();
    std::fs::write(dst.join("rewrites/spread-again.yaml"), text).unwrap();
    Utf8PathBuf::from_path_buf(dst).unwrap()
}

fn loaded(root: &Utf8PathBuf) -> pact_loader::serving::Checked {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    pact_loader::serving::checked(root, &schema, &models)
}

/// An empty patch, and a `produces` with no patch at all, are refused by
/// `pact check`.
///
/// Mutation, measured: treating an empty patch as a patch fails the first
/// assertion; checking the patch only when `produces` names one fails the
/// second.
#[test]
fn pact_check_refuses_a_rewrite_with_no_patch() {
    assert_refused(&check(catalogue_with(&record("produces: {into: deployment, patch: {}}\n"))), RULE);
    assert_refused(&check(catalogue_with(&record("produces: {into: deployment}\n"))), RULE);
}

/// `records` leaves an IR-only rewrite out, with its refusal, and
/// `enumerate` never gives a candidate of it on an IR where the same record
/// with a patch is matched.
///
/// Mutation, measured: `records` keeping a record whose check found errors
/// gives the IR-only record a candidate here (its patch is `{}`) and fails
/// the last assertion.
#[test]
fn the_matcher_never_sees_an_ir_only_rewrite() {
    let ir = IrBuilder::new("moe-pd")
        .key(pact_ir::testing::TEST_SPEC, Some("sha256:0123456789ab0000000000000000000000000000000000000000000000000000"))
        .node("moe-pd#work/write-answer", Level::L3, "flow.ask")
        .kind("moe-pd#work/write-answer", "decode")
        .build();
    let metrics: [MetricSample; 0] = [];
    let with_patch = loaded(&catalogue_with(&record(
        "produces:\n  into: deployment\n  patch:\n    pools: {\"bind:pool\": {settings: {expert.placement: static}}}\n",
    )));
    assert!(!with_patch.diags.has_errors(), "{}", with_patch.diags.render());
    let found = enumerate(&ir, &with_patch.catalogue(), &metrics);
    assert!(found.iter().any(|c| c.rewrite == "spread-again"), "{found:#?}");

    let ir_only = loaded(&catalogue_with(&record("produces: {into: deployment, patch: {}}\n")));
    let (read, refused) = records(&ir_only.catalogue());
    assert!(read.iter().all(|r| r.name != "spread-again"));
    assert!(refused.iter().any(|r| r.rule == RULE && r.path.as_deref() == Some("rewrites.spread-again")), "{refused:#?}");
    let found = enumerate(&ir, &ir_only.catalogue(), &metrics);
    assert!(found.iter().all(|c| c.rewrite != "spread-again"), "{found:#?}");
}
