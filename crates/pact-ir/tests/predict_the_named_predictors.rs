//! The two named predictors of D9 (`spec/serving-ir.yaml` `predictors:`),
//! held on `tests/trees/serving-plan`: what each reads, what it says, and
//! that it says "unknown" — with why — when an input it reads is unknown,
//! never a guess (plan §5 "an input a predictor reads is unknown").
//!
//! `measured-elsewhere@1` copies another deployment's measurement (same
//! model, engine, device class and packages) at the demand's prompts, as
//! the binding reads a measured row, `low = high`; `memory-bandwidth-bound@1`
//! is a floor on the time between words: weights' bytes ÷ (the class's
//! memory bandwidth × tp), `high` unknown.
//!
//! Mutations, measured: matching a measurement on model and engine only
//! (not class) fails `measured_elsewhere_needs_the_same_class`; copying the
//! subject's own measurement fails `measured_elsewhere_never_copies_its_own`;
//! dividing by bandwidth without `tp` fails `the_bound_divides_by_tp`;
//! writing a `high` for the bound fails `the_bound_is_a_floor`; reading
//! past a curve's top (extrapolating) fails `measured_elsewhere_never_reads_past_the_longest_input`.

mod support;

use camino::Utf8Path;
use pact_ir::ir;
use pact_ir::optimise::Term;
use pact_ir::predict::{METHODS, PoolSubject, Prompts, Said, Subject, say};
use support::*;

fn plan_tree() -> pact_loader::serving::Checked {
    let c = checked(&utf8(repo().join("tests/trees/serving-plan")));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn subject(cluster: &str, engine: &str, class: &str, tp: i64, packages: &[&str], prompts: Option<Prompts>) -> Subject {
    Subject {
        deployment: "draft".to_string(),
        cluster: cluster.to_string(),
        packages: packages.iter().map(|p| p.to_string()).collect(),
        pools: vec![PoolSubject {
            name: "together".to_string(),
            engine: engine.to_string(),
            models: vec!["chat-model-x".to_string()],
            class: Some(class.to_string()),
            layout: std::collections::BTreeMap::from([("tp".to_string(), tp)]),
            streams: true,
        }],
        prompts,
    }
}

const PROMPTS: Option<Prompts> = Some(Prompts { p95: 4000.0, largest: 6000.0 });

fn by<'a>(said: &'a [Said], model: &str, word: &str) -> &'a Said {
    said.iter()
        .find(|s| s.prediction.model == model && s.prediction.term == Term::Latency(word.to_string()).word())
        .unwrap_or_else(|| panic!("{model} said nothing of {word}: {said:?}"))
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

#[test]
fn the_methods_are_the_tables_rows() {
    let table: Vec<String> = ir::predictors().iter().map(ir::PredictorRow::model).collect();
    assert_eq!(table, METHODS.to_vec(), "one closed list with spec/serving-ir.yaml `predictors:`");
    for row in ir::predictors() {
        assert!(pact_ir::predict::Method::of(&row).is_some(), "{} has a method", row.model());
    }
}

#[test]
fn measured_elsewhere_copies_low_equal_to_high() {
    let c = plan_tree();
    let said = say(&c.catalogue(), &subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], PROMPTS), &[]);
    let first = by(&said, "measured-elsewhere@1", "first-reply-within");
    // input-seconds(4000) + 1 / output-per-second(4000), on chat-x-a's curves.
    let want = 0.10 + 0.80 * (3000.0 / 15000.0) + 1.0 / (50.0 - 10.0 * (3000.0 / 15000.0));
    assert!(close(first.prediction.low, want), "{first:?}");
    assert_eq!(first.prediction.low, first.prediction.high, "copied: low = high");
    assert_eq!(first.prediction.fidelity, "measured-elsewhere");
    assert_eq!(first.prediction.unit, "s");
    let from = first.from.as_deref().unwrap();
    assert!(from.contains("measurements/chat-x-a.yaml") && from.contains("p95") && from.contains("400 samples"), "{from}");
    let per_word = by(&said, "measured-elsewhere@1", "per-word-under");
    assert!(close(per_word.prediction.low, 1.0 / (50.0 - 10.0 * (5000.0 / 15000.0))), "{per_word:?}");
}

#[test]
fn measured_elsewhere_needs_the_same_class() {
    let c = plan_tree();
    for s in [
        subject("site-b", "engine-a", "small-24g", 2, &["one-pool@1"], PROMPTS),
        subject("site-a", "engine-b", "big-80g", 1, &["one-pool@1"], PROMPTS),
        subject("site-a", "engine-a", "big-80g", 1, &["two-pools@1"], PROMPTS),
    ] {
        let said = say(&c.catalogue(), &s, &[]);
        let first = by(&said, "measured-elsewhere@1", "first-reply-within");
        assert_eq!((first.prediction.low, first.prediction.high), (None, None), "{s:?}");
        assert!(first.why.as_deref().unwrap().starts_with("no other deployment of 'chat-model-x'"), "{first:?}");
    }
}

#[test]
fn measured_elsewhere_never_copies_its_own() {
    let c = plan_tree();
    let mut s = subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], PROMPTS);
    s.deployment = "chat-x-a".to_string();
    let said = say(&c.catalogue(), &s, &[]);
    assert_eq!(by(&said, "measured-elsewhere@1", "per-word-under").prediction.low, None);
}

#[test]
fn measured_elsewhere_never_reads_past_the_longest_input() {
    let c = plan_tree();
    let s = subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], Some(Prompts { p95: 4000.0, largest: 20000.0 }));
    let said = say(&c.catalogue(), &s, &[]);
    let per_word = by(&said, "measured-elsewhere@1", "per-word-under");
    assert_eq!(per_word.prediction.low, None);
    assert!(per_word.why.as_deref().unwrap().contains("past the longest input"), "{per_word:?}");
    assert!(by(&said, "measured-elsewhere@1", "first-reply-within").prediction.low.is_some(), "the p95 prompt is inside");
    // No demand measured: no prompt to read at.
    let said = say(&c.catalogue(), &subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], None), &[]);
    assert!(by(&said, "measured-elsewhere@1", "first-reply-within").why.as_deref().unwrap().contains("no prompt length"));
}

#[test]
fn measured_elsewhere_needs_a_harness_and_a_sample_size() {
    let root = overlay_plan(&[("measurements/chat-x-a.yaml", "  sample-size: 400\n", "")]);
    let c = checked(&root);
    let said = say(&c.catalogue(), &subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], PROMPTS), &[]);
    let first = by(&said, "measured-elsewhere@1", "first-reply-within");
    assert_eq!(first.prediction.low, None);
    assert!(first.why.as_deref().unwrap().contains("names no harness or sample size"), "{first:?}");
}

#[test]
fn the_bound_divides_by_tp() {
    let c = plan_tree();
    let one = say(&c.catalogue(), &subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], PROMPTS), &[]);
    let two = say(&c.catalogue(), &subject("site-a", "engine-a", "big-80g", 2, &["one-pool@1"], PROMPTS), &[]);
    let low = |s: &[Said]| by(s, "memory-bandwidth-bound@1", "per-word-under").prediction.low.unwrap();
    assert!((low(&one) - 28e9 / 3.35e12).abs() < 1e-12, "{}", low(&one));
    assert!((low(&two) - low(&one) / 2.0).abs() < 1e-12);
}

#[test]
fn the_bound_is_a_floor() {
    let c = plan_tree();
    let said = say(&c.catalogue(), &subject("site-b", "engine-a", "small-24g", 2, &["one-pool@1"], None), &[]);
    let b = by(&said, "memory-bandwidth-bound@1", "per-word-under");
    assert!(close(b.prediction.low, 28e9 / (1e12 * 2.0)), "{b:?}");
    assert_eq!(b.prediction.high, None, "a floor says no high");
    assert_eq!(b.prediction.fidelity, "bound");
    assert!(said.iter().all(|s| !(s.prediction.model == "memory-bandwidth-bound@1" && s.prediction.term.ends_with("first-reply-within"))));
}

#[test]
fn the_bound_is_unknown_when_an_input_it_reads_is() {
    let root = overlay_plan(&[("clusters/site-a/cluster.yaml", "    memory-bandwidth: {value: \"3.35 TB/s\", provenance: {source: \"the device's data sheet (illustrative)\"}}\n", "")]);
    let c = checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let said = say(&c.catalogue(), &subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], PROMPTS), &[]);
    let b = by(&said, "memory-bandwidth-bound@1", "per-word-under");
    assert_eq!((b.prediction.low, b.prediction.high), (None, None));
    assert!(b.why.as_deref().unwrap().contains("records no `memory-bandwidth`"), "{b:?}");
    // A pool that streams no tokens has no time between words to bound.
    let mut quiet = subject("site-b", "engine-a", "small-24g", 1, &["one-pool@1"], None);
    quiet.pools[0].streams = false;
    let said = say(&c.catalogue(), &quiet, &[]);
    assert!(said.iter().all(|s| s.prediction.model != "memory-bandwidth-bound@1"), "{said:?}");
}

#[test]
fn terms_choose_what_is_said() {
    let c = plan_tree();
    let s = subject("site-a", "engine-a", "big-80g", 1, &["one-pool@1"], PROMPTS);
    let said = say(&c.catalogue(), &s, &[Term::Latency("first-reply-within".to_string())]);
    assert!(!said.is_empty());
    assert!(said.iter().all(|s| s.prediction.term == "latency:first-reply-within"), "{said:?}");
    assert!(say(&c.catalogue(), &s, &[Term::Cost]).is_empty(), "no predictor predicts cost");
}

/// A copy of `tests/trees/serving-plan` with lines taken out or changed.
fn overlay_plan(changes: &[(&str, &str, &str)]) -> camino::Utf8PathBuf {
    let dst = fresh("predict");
    copy_tree(&repo().join("tests/trees/serving-plan"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    Utf8Path::from_path(&dst).unwrap().to_path_buf()
}
