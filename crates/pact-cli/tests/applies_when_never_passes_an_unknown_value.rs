//! **`applies-when` never passes an unknown value** (docs/102 §7.5; the hold
//! conditions' rule of docs/102 §8, phases 3-4; plan §5 "an unknown metric in
//! `applies-when`").
//!
//! A measured condition reads the one sample of its name and statistic, at
//! its quantile, over exactly its window, measured on the deployment's
//! revision (the IR's lock). A sample that is missing, `null`, of another
//! window, quantile, statistic or revision, of the whole deployment (no
//! revision), samples that disagree, or an IR with no lock at all: each is
//! unknown, and unknown never holds, so no candidate is made. The same
//! rewrite on the same IR with the one right sample is a candidate, so it is
//! the value, not the match, that keeps each case out.

mod serving_support;

use camino::Utf8PathBuf;
use pact_control::observed::MetricSample;
use pact_ir::ir::{Ir, Level};
use pact_ir::rewrite::enumerate;
use pact_ir::testing::IrBuilder;
use serving_support::{copy_tree, example, fresh, repo, tree};

const LOCK: &str = "sha256:abcdef0123456789000000000000000000000000000000000000000000000000";
const REVISION: &str = "abcdef012345";

fn catalogue() -> pact_loader::serving::Checked {
    let dst = fresh("unknown-never-holds");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-rewrites"), &dst);
    let root = Utf8PathBuf::from_path_buf(dst).unwrap();
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn ir(lock: Option<&str>) -> Ir {
    IrBuilder::new("moe-narrow")
        .key(pact_ir::testing::TEST_SPEC, lock)
        .node("moe-narrow#work/write-answer", Level::L3, "flow.ask")
        .kind("moe-narrow#work/write-answer", "decode")
        .build()
}

/// decode-to-wide-ep's measured condition: batch-size, percentile p50 over
/// 1h, more than 128.
fn right() -> MetricSample {
    MetricSample {
        name: "batch-size".to_string(),
        statistic: "percentile".to_string(),
        at: Some("p50".to_string()),
        over: Some("1h".to_string()),
        value: Some(200.0),
        samples: 5000,
        revision: Some(REVISION.to_string()),
    }
}

fn proposed(c: &pact_loader::serving::Checked, ir: &Ir, metrics: &[MetricSample]) -> bool {
    enumerate(ir, &c.catalogue(), metrics).iter().any(|x| x.rewrite == "decode-to-wide-ep")
}

/// Every unknown is no candidate; the one right sample is one.
///
/// Mutation, measured: matching any window fails the window case; ignoring
/// the revision fails the revision cases; taking the first of samples that
/// disagree fails that case; letting an unlocked IR read a sample of any
/// revision fails the unlocked case. (A `null` read as 0 would not move this
/// test — 0 is not more than 128 either — so the `null` case is held with a
/// `less-than` below.)
#[test]
fn an_unknown_measured_value_never_holds() {
    let c = catalogue();
    let locked = ir(Some(LOCK));
    assert!(proposed(&c, &locked, &[right()]), "the right sample is a candidate");
    let with = |f: &dyn Fn(&mut MetricSample)| {
        let mut s = right();
        f(&mut s);
        vec![s]
    };
    let cases: Vec<(&str, Vec<MetricSample>)> = vec![
        ("no sample at all", vec![]),
        ("another measured value", with(&|s| s.name = "batch-tokens".to_string())),
        ("no value", with(&|s| s.value = None)),
        ("another window", with(&|s| s.over = Some("5m".to_string()))),
        ("no window", with(&|s| s.over = None)),
        ("another quantile", with(&|s| s.at = Some("p95".to_string()))),
        ("another statistic", with(&|s| s.statistic = "mean".to_string())),
        ("another revision", with(&|s| s.revision = Some("000000000000".to_string()))),
        ("the whole deployment", with(&|s| s.revision = None)),
        ("samples that disagree", vec![right(), MetricSample { value: Some(100.0), samples: 10, ..right() }]),
    ];
    for (what, metrics) in cases {
        assert!(!proposed(&c, &locked, &metrics), "{what}: an unknown value held");
    }
    assert!(!proposed(&c, &ir(None), &[right()]), "an unlocked IR: no sample is of its revision");
    // The same window written another way is the same window.
    assert!(proposed(&c, &locked, &with(&|s| s.over = Some("60m".to_string()))));
}

/// A `null` sample against `less-than` (where a `null` read as 0 would
/// hold) is still unknown.
///
/// Mutation, measured: reading a `null` value as 0 — where the value is read
/// and where samples are held to agree — fails this test. (Either alone does
/// not: the other still makes the `null` unknown.)
#[test]
fn a_null_is_not_zero() {
    let c = catalogue();
    let locked = IrBuilder::new("chat-b-pd")
        .key(pact_ir::testing::TEST_SPEC, Some(LOCK))
        .node("chat-b-pd#work/write-answer", Level::L3, "flow.ask")
        .kind("chat-b-pd#work/write-answer", "decode")
        .build();
    let p95 = |value: Option<f64>| MetricSample { at: Some("p95".to_string()), value, ..right() };
    let capture = |metrics: &[MetricSample]| enumerate(&locked, &c.catalogue(), metrics).iter().any(|x| x.rewrite == "capture-graphs");
    assert!(capture(&[p95(Some(8.0))]), "small batches: a candidate");
    assert!(!capture(&[p95(Some(64.0))]), "large batches: none");
    assert!(!capture(&[p95(None)]), "no value: unknown, none");
}
