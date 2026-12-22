//! **A research rewrite is never enumerated** (plan §4.3: "`status:
//! research` rewrites are checked and never enumerated").
//!
//! `tests/trees/serving-rewrites/rewrites/pin-experts.yaml` is `status:
//! research`. It checks clean like any other record and `records` reads it,
//! but `enumerate` gives no candidate of it — on moe-pd, where it reads no
//! measured value and every fact it reads holds, so the same record
//! `released` is a candidate at once.

mod serving_support;

use camino::Utf8PathBuf;
use pact_control::observed::MetricSample;
use pact_ir::ir::Level;
use pact_ir::rewrite::{enumerate, records};
use pact_ir::testing::IrBuilder;
use serving_support::{assert_clean, check_with, copy_tree, example, fresh, repo, tree};

fn catalogue(status: &str) -> (Utf8PathBuf, pact_loader::serving::Checked) {
    let dst = fresh("research-rewrite");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-rewrites"), &dst);
    let file = dst.join("rewrites/pin-experts.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("status: research\n"), "the fixture drifted");
    std::fs::write(&file, text.replacen("status: research\n", &format!("status: {status}\n"), 1)).unwrap();
    let root = Utf8PathBuf::from_path_buf(dst).unwrap();
    let schema_text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&schema_text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    (root, c)
}

/// Checked and read, never a candidate; released, a candidate.
///
/// Mutation, measured: dropping the research filter from `enumerate` fails
/// the second assertion; filtering on `released` only (so `service` is left
/// out too) fails the last.
#[test]
fn a_research_rewrite_is_checked_and_never_enumerated() {
    let ir = IrBuilder::new("moe-pd").node("moe-pd#work/write-answer", Level::L3, "flow.ask").kind("moe-pd#work/write-answer", "decode").build();
    let none: [MetricSample; 0] = [];
    let (root, research) = catalogue("research");
    assert_clean(&check_with(&["--deny-warnings"], root.as_std_path()));
    let (read, _) = records(&research.catalogue());
    assert!(read.iter().any(|r| r.name == "pin-experts" && r.status == "research"));
    let found = enumerate(&ir, &research.catalogue(), &none);
    assert!(found.iter().all(|c| c.rewrite != "pin-experts"), "{found:#?}");
    for status in ["released", "service"] {
        let (_, c) = catalogue(status);
        let found = enumerate(&ir, &c.catalogue(), &none);
        assert!(found.iter().any(|c| c.rewrite == "pin-experts"), "{status}: {found:#?}");
    }
}
