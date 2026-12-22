//! An agent's promises are the lengths its `limits:` writes, and for the
//! words it leaves out, the lengths its `feel:` stands for in
//! `spec/serving-fit.yaml` `feels:` — marked **implied**, so every verdict
//! resting on one is provisional (docs/101 §5.1, docs/26 §6). The table is
//! the one the Python adapters read (`slo.py`'s `FEELS`), held equal here so
//! one word never means two lengths.

use std::collections::BTreeMap;

use camino::Utf8Path;
use pact_control::demand::derive::derive_all;
use pact_doc::Node;

fn workspace(limits: &str) -> Node {
    let text = format!("name: w\nagents:\n  a:\n    limits: {limits}\n");
    pact_doc::parse_yaml(&text, Utf8Path::new("w.yaml")).unwrap()
}

fn promises(limits: &str) -> (BTreeMap<String, String>, Vec<String>) {
    let d = derive_all(&workspace(limits), None, None).unwrap();
    (d[0].demand.promises.clone(), d[0].demand.implied.clone())
}

/// Mutation, measured: letting the `feel:` row overwrite a length the
/// author wrote fails this; so does not marking the row's words implied.
#[test]
fn a_feel_fills_only_what_the_author_left_out_and_says_so() {
    let (p, implied) = promises("{feel: interactive, finishes-within: 45s}");
    assert_eq!(p.get("first-reply-within").map(String::as_str), Some("1s"));
    assert_eq!(implied, ["first-reply-within"]);
    assert_eq!(p.get("finishes-within").map(String::as_str), Some("45s"), "the author's line wins");
    assert!(!p.contains_key("per-word-under"), "no feel row writes it, and nothing invents it");

    let (p, implied) = promises("{first-reply-within: 2s, per-word-under: 50ms}");
    assert_eq!(p.len(), 2);
    assert!(implied.is_empty(), "nothing is implied without a feel");

    let (p, implied) = promises("{feel: background}");
    assert_eq!((p.get("first-reply-within").map(String::as_str), p.get("finishes-within").map(String::as_str)), (Some("10s"), Some("600s")));
    assert_eq!(implied, ["finishes-within", "first-reply-within"]);
}

/// An agent's `limits.measured-at` is the statistic its promises are held
/// at, carried to the binding in the deployment's word for it
/// (`promises.statistic`), written and never implied — so a p99 promise is
/// bound as a p99, not read at the p95 a demand without one is read at (D12).
///
/// Mutation, measured: not reading `measured-at` in `derive::promises` fails
/// the first assertion; marking it implied fails the second.
#[test]
fn measured_at_is_the_statistic_the_promises_are_held_at() {
    let (p, implied) = promises("{first-reply-within: 2s, measured-at: p99}");
    assert_eq!(p.get("statistic").map(String::as_str), Some("p99"));
    assert!(implied.is_empty(), "written, never implied");
    let (p, implied) = promises("{feel: interactive, measured-at: p50}");
    assert_eq!(p.get("statistic").map(String::as_str), Some("p50"));
    assert_eq!(implied, ["finishes-within", "first-reply-within"], "a feel never implies a statistic");
    let (p, _) = promises("{first-reply-within: 2s}");
    assert!(!p.contains_key("statistic"), "nothing invents one");
}

/// `slo.py`'s `FEELS`, read as text: feel → (first reply, finishes) seconds.
fn python_feels() -> BTreeMap<String, (f64, f64)> {
    let file = Utf8Path::new(env!("CARGO_MANIFEST_DIR")).join("../../adapters/python/src/pact_adapters/slo.py");
    let text = std::fs::read_to_string(&file).unwrap();
    let start = text.find("\nFEELS").expect("slo.py defines FEELS");
    let block = &text[start..];
    let block = &block[..block.find("\n}").expect("FEELS ends")];
    let mut out = BTreeMap::new();
    for line in block.lines().map(str::trim).filter(|l| l.starts_with('"')) {
        let line = line.trim_end_matches(',');
        let Some((name, pair)) = line.split_once(':') else { continue };
        let name = name.trim().trim_matches('"').to_string();
        let pair = pair.trim().trim_start_matches('(').trim_end_matches(')');
        let (a, b) = pair.split_once(',').unwrap();
        out.insert(name, (a.trim().parse().unwrap(), b.trim().parse().unwrap()));
    }
    out
}

/// The mutation it exists for is an edit to either table; neither file is
/// this slice's, so none was made. What it compares is every row, both
/// figures, read through the specification's own duration reader, so a row
/// moved, dropped or added on one side alone fails it.
#[test]
fn the_feels_table_is_the_one_the_python_adapters_read() {
    let python = python_feels();
    assert_eq!(python.len(), 5, "{python:?}");
    let fit = pact_loader::serving::lock::serving_fit().unwrap();
    let mut rust = BTreeMap::new();
    for row in fit.get("feels").and_then(Node::as_list).unwrap() {
        let s = |k: &str| pact_control::duration(row.get(k).and_then(pact_loader::serving::text_of).unwrap().as_str()).unwrap().as_secs_f64();
        rust.insert(row.get("feel").and_then(pact_loader::serving::text_of).unwrap(), (s("first-reply-within"), s("finishes-within")));
    }
    assert_eq!(rust, python);
}
