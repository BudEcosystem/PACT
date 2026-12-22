//! `figures::bind` (docs/26 §6, docs/101 §5.2): a demand, built by hand as
//! `pact demand` would derive it, bound against the measured rows of
//! `tests/trees/serving-figures` over `examples/serving` — chat-model-a on
//! chat-a, chat-model-b on chat-b-pd. Every figure is illustrative.
//!
//! chat-a's table: input-seconds {1000: 0.12, 4000: 0.41}, output-per-second
//! {1000: 48, 4000: 41}. chat-b-pd's: input-seconds {1000: 0.15, 4000: 0.45,
//! 16000: 1.9, 32000: 4.2}, output-per-second {1000: 52, 4000: 47, 16000:
//! 40, 32000: 33}, prefix reuse guaranteed.

mod support;

use std::collections::BTreeMap;

use camino::Utf8PathBuf;
use pact_control::demand::{Demand, RequestShape, Spread, Turns};
use pact_control::figures::bind::bind;
use pact_control::figures::report_json;
use pact_loader::serving::Checked;
use serde_json::json;
use support::*;

fn with_row(dir: &Utf8PathBuf) {
    let file = dir.join("catalog.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    if !text.contains("called-as: chat-b") {
        let line = "        deployment: chat-b-pd\n";
        let row = "        deployment: chat-b-pd\n        called-as: chat-b\n        serves: [chat]\n";
        std::fs::write(&file, text.replacen(line, row, 1)).unwrap();
    }
}

fn figures(changes: &[(&str, &str, &str)]) -> Checked {
    let dir = overlay("serving-figures", changes);
    with_row(&dir);
    checked(&dir)
}

fn spread(at_least: f64, typical: f64, p95: f64, at_most: f64) -> Spread {
    Spread {
        at_least,
        typical,
        p95,
        at_most,
        samples: 40,
    }
}

/// An agent of `steps` turns whose prompt grows from 1000 to 4000 tokens,
/// answering 200 at p95, repeating 900 of each prompt, under `promises`.
fn demand(steps: f64, promises: &[(&str, &str)], implied: &[&str]) -> Demand {
    Demand {
        workspace: "desk".to_string(),
        agent: Some("desk".to_string()),
        model: "chat-model-b".to_string(),
        promises: promises.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect::<BTreeMap<_, _>>(),
        implied: implied.iter().map(|s| (*s).to_string()).collect(),
        requests: vec![RequestShape {
            share: 1.0,
            input: spread(1000.0, 2500.0, 3000.0, 4000.0),
            output: spread(50.0, 150.0, 200.0, 300.0),
            images: None,
            audio_seconds: None,
        }],
        turns: (steps > 1.0).then(|| Turns {
            per_session: spread(1.0, steps, steps, steps),
            gap_seconds: spread(5.0, 20.0, 41.0, 60.0),
        }),
        reuse: Some(spread(0.0, 900.0, 1500.0, 3000.0)),
        volume: "host's".to_string(),
        ..Demand::default()
    }
}

/// Both bounds are printed and the pessimistic one decides when reuse is
/// only opportunistic; a guaranteed reuse lets the optimistic one decide.
/// Four steps: prompts 1000, 2000, 3000, 4000; each answer 200 tokens.
///
/// Mutation, measured: deciding on the optimistic bound whatever the reuse
/// binds the opportunistic case and fails it; never deciding on it fails
/// the guaranteed case.
#[test]
fn bind_is_pessimistic_unless_reuse_is_guaranteed() {
    // Pessimistic run on chat-b-pd: Σ input(p) + 200 / output(p) = 1.2 s of
    // prefill + 16.185 s of answers ≈ 17.385 s; with 900 tokens reused from
    // the second step on, 0.93 s of prefill ≈ 17.115 s.
    let d = demand(4.0, &[("finishes-within", "17.2s")], &[]);
    let guaranteed = figures(&[]);
    let r = bind(&d, &guaranteed.catalogue(), None);
    assert_eq!(r.row.as_deref(), Some("chat-model-b"));
    assert!(r.binds, "{}", report_json(&r));
    assert_eq!(r.optimistic["decides"], json!(true));
    assert_eq!(r.pessimistic["decides"], json!(false));
    assert_ne!(r.pessimistic["run"], r.optimistic["run"], "both bounds are printed");

    // The cache now forgets sooner than the p95 gap between turns: reuse is
    // opportunistic, and the pessimistic bound decides.
    let opportunistic = figures(&[("deployments/chat-b-pd/deployment.yaml", "forgets: {after: 60s}", "forgets: {after: 30s}")]);
    let r = bind(&d, &opportunistic.catalogue(), None);
    assert!(!r.binds, "{}", report_json(&r));
    assert_eq!(r.refused_on, vec!["finishes-within".to_string()]);
    assert_eq!(r.pessimistic["decides"], json!(true));
}

/// `per-word-under` reads the slowest stream, at the largest prompt; a
/// figure past the longest input measured is unknown, and a promise on an
/// unknown figure cannot be made.
///
/// Mutation, measured: reading the per-word rate at the first prompt
/// (1000, 52/s → 19.3ms) binds `20ms` on chat-b-pd and fails the first
/// case; reading `None` as holding fails the second.
#[test]
fn per_word_reads_the_largest_prompt_and_unknown_refuses() {
    let c = figures(&[]);
    // At 4000 tokens chat-b-pd streams 47 a second: 21.3ms a word.
    let r = bind(&demand(4.0, &[("per-word-under", "20ms")], &[]), &c.catalogue(), None);
    assert!(!r.binds);
    assert_eq!(r.refused_on, vec!["per-word-under".to_string()]);
    assert_eq!(r.pessimistic["per-word"], json!("22ms"));

    let mut long = demand(4.0, &[("per-word-under", "50ms")], &[]);
    long.requests[0].input.at_most = 40000.0;
    let r = bind(&long, &c.catalogue(), None);
    assert!(!r.binds, "past 32000 tokens nothing was measured");
    assert_eq!(r.pessimistic["per-word"], json!("unknown"));
    assert_eq!(r.pessimistic["verdicts"]["per-word-under"]["holds"], json!(null));
}

/// On a refusal, the first other measured row, in name order, that would
/// bind is named.
///
/// Mutation, measured: leaving `would_bind` unset fails the first case;
/// naming the refused row itself fails it too.
#[test]
fn a_refused_binding_names_a_row_that_would_bind() {
    let c = figures(&[]);
    // At 4000 tokens chat-a streams 41 a second (24.4ms a word), chat-b-pd 47
    // (21.3ms).
    let d = demand(1.0, &[("per-word-under", "23ms")], &[]);
    let r = bind(&d, &c.catalogue(), Some("chat-model-a"));
    assert!(!r.binds);
    assert_eq!(r.would_bind.as_deref(), Some("chat-model-b"));
    // Nothing binds 10ms: no row is named.
    let r = bind(&demand(1.0, &[("per-word-under", "10ms")], &[]), &c.catalogue(), Some("chat-model-a"));
    assert_eq!(r.would_bind, None);
    // A row nobody measured is refused on every promise, and still named
    // the one that would bind.
    let r = bind(&d, &c.catalogue(), Some("vector-model-a"));
    assert!(!r.binds);
    assert_eq!(r.would_bind.as_deref(), Some("chat-model-b"));
}

/// A promise the demand only implies (from `feel:`) never refuses: the
/// verdict is provisional.
///
/// Mutation, measured: counting an implied promise as written makes the
/// first case refuse; dropping `provisional` fails both.
#[test]
fn an_implied_promise_makes_the_verdict_provisional() {
    let c = figures(&[]);
    // First reply at the p95 prompt (3000) on chat-b-pd, whose reuse is
    // guaranteed: 2100 tokens read, 0.26 s + 1/48.67 ≈ 0.281 s.
    let feel = demand(1.0, &[("first-reply-within", "250ms")], &["first-reply-within"]);
    let r = bind(&feel, &c.catalogue(), None);
    assert!(r.binds, "{}", report_json(&r));
    assert!(r.provisional);
    assert_eq!(r.refused_on, vec!["first-reply-within".to_string()], "the implied line that would refuse is named");

    let ok = demand(1.0, &[("first-reply-within", "1s")], &["first-reply-within"]);
    let r = bind(&ok, &c.catalogue(), None);
    assert!(r.binds && r.provisional && r.refused_on.is_empty());

    let written = demand(1.0, &[("first-reply-within", "250ms")], &[]);
    let r = bind(&written, &c.catalogue(), None);
    assert!(!r.binds && !r.provisional);
}

/// The report reads the same every time, keys in one order.
#[test]
fn a_bind_report_is_one_document() {
    let c = figures(&[]);
    let d = demand(4.0, &[("first-reply-within", "1s"), ("per-word-under", "50ms")], &[]);
    let a = report_json(&bind(&d, &c.catalogue(), None)).to_string();
    let b = report_json(&bind(&d, &c.catalogue(), None)).to_string();
    assert_eq!(a, b);
    let keys: Vec<String> = serde_json::from_str::<serde_json::Value>(&a)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, ["agent", "row", "binds", "provisional", "provisional-on", "refused-on", "would-bind", "pessimistic", "optimistic"]);
}
