//! A measurement's statistic is read (phase 6, D12; docs/102 §17.12 "a
//! measurement's `statistic` carried into what it publishes and binds"):
//! `figures::bind` keeps a promise word only on figures held at the same or
//! a higher percentile (p50 < p95 < p99); a figure at a lower one, at none
//! stated, or a promise over the mean is never satisfied — the word is
//! provisional and its verdict says which statistic was measured and which
//! promised; a row named as one that would bind keeps every promise at its
//! statistic; and `figures::publish` writes `speed.statistic` beside
//! `first-words-within`. On `tests/trees/serving-figures` over
//! `examples/serving`: chat-model-b on chat-b-pd (measured at p95), and
//! chat-model-a on chat-a (measured at p95). Every figure is illustrative.

mod support;

use std::collections::BTreeMap;

use camino::Utf8PathBuf;
use pact_control::demand::{Demand, RequestShape, Spread};
use pact_control::figures::bind::bind;
use pact_control::figures::publish::publish;
use pact_control::figures::report_json;
use pact_loader::serving::Checked;
use serde_json::json;
use support::*;

const MEASUREMENT: &str = "measurements/chat-b-pd.yaml";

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

/// chat-b-pd measured at `statistic` (`None`: the line taken out).
fn measured_at(statistic: Option<&str>) -> Checked {
    let to = statistic.map_or_else(String::new, |s| format!("statistic: {s}\n"));
    figures(&[(MEASUREMENT, "statistic: p95\n", &to)])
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

/// One step, prompts 1000 to 4000 tokens, under `promises` (all written by
/// the agent, none implied).
fn demand(model: &str, promises: &[(&str, &str)]) -> Demand {
    Demand {
        workspace: "desk".to_string(),
        agent: Some("desk".to_string()),
        model: model.to_string(),
        promises: promises.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect::<BTreeMap<_, _>>(),
        requests: vec![RequestShape {
            share: 1.0,
            input: spread(1000.0, 2500.0, 3000.0, 4000.0),
            output: spread(50.0, 150.0, 200.0, 300.0),
            images: None,
            audio_seconds: None,
        }],
        volume: "host's".to_string(),
        ..Demand::default()
    }
}

/// The verdict of `word` in the bound that decides.
fn verdict(r: &pact_control::figures::BindReport, word: &str) -> serde_json::Value {
    let deciding = if r.pessimistic["decides"] == json!(true) { &r.pessimistic } else { &r.optimistic };
    deciding["verdicts"][word].clone()
}

/// A first reply of 1s at chat-b-pd holds on its figures (≈ 0.28 s). At p95
/// and p99 it keeps the p95 promise an agent's limits are read at when they
/// say none; at p50 it never does: the word is provisional, not satisfied,
/// and the verdict says p50 was measured and p95 promised.
///
/// Mutation, measured: dropping the percentile comparison
/// (`Coverage::of` → `Covers` for any stated statistic) binds the p50 row
/// with nothing provisional and fails the p50 case.
#[test]
fn a_p50_figure_never_keeps_a_p95_promise() {
    let d = demand("chat-model-b", &[("first-reply-within", "1s")]);
    for (at, keeps) in [("p95", true), ("p99", true), ("p50", false)] {
        let c = measured_at(Some(at));
        let r = bind(&d, &c.catalogue(), None);
        let v = verdict(&r, "first-reply-within");
        assert_eq!(v["holds"], json!(true), "{at}: the sum holds: {}", report_json(&r));
        assert_eq!(v["statistic"]["measured"], json!(at));
        assert_eq!(v["statistic"]["promised"], json!("p95"));
        assert_eq!(v["statistic"]["keeps"], json!(keeps), "{at}: {}", report_json(&r));
        assert!(r.binds, "a sum that holds is never refused on its statistic alone");
        assert!(r.refused_on.is_empty());
        if keeps {
            assert!(!r.provisional && r.provisional_on.is_empty(), "{at}: {}", report_json(&r));
        } else {
            assert!(r.provisional, "{}", report_json(&r));
            assert_eq!(r.provisional_on, ["first-reply-within"]);
            let says = v["statistic"]["says"].as_str().unwrap();
            assert!(says.contains("measured at p50, promised at p95"), "{says}");
        }
    }
}

/// The promise's own statistic is read: a p99 promise is not kept by a p95
/// figure, and a p50 promise is.
///
/// Mutation, measured: reading every promise at p95 (ignoring
/// `promises.statistic`) fails both cases.
#[test]
fn the_promise_says_its_own_statistic() {
    let c = measured_at(Some("p95"));
    let p99 = demand("chat-model-b", &[("first-reply-within", "1s"), ("statistic", "p99")]);
    let r = bind(&p99, &c.catalogue(), None);
    assert_eq!(r.provisional_on, ["first-reply-within"], "{}", report_json(&r));
    let p50 = demand("chat-model-b", &[("first-reply-within", "1s"), ("statistic", "p50")]);
    let r = bind(&p50, &c.catalogue(), None);
    assert!(r.provisional_on.is_empty() && !r.provisional, "{}", report_json(&r));
}

/// A measurement that states no statistic, and a promise over the mean,
/// are never satisfied: the words are provisional and the verdict says why.
///
/// Mutation, measured: treating an unstated statistic as covering fails the
/// first case; reading a `mean` promise as a p50 one (kept by a p99 figure)
/// fails the second.
#[test]
fn no_statistic_and_a_mean_promise_keep_nothing() {
    let unstated = measured_at(None);
    let d = demand("chat-model-b", &[("first-reply-within", "1s")]);
    let r = bind(&d, &unstated.catalogue(), None);
    assert!(r.binds && r.provisional, "{}", report_json(&r));
    assert_eq!(r.provisional_on, ["first-reply-within"]);
    let v = verdict(&r, "first-reply-within");
    assert_eq!(v["statistic"]["measured"], json!(null));
    assert!(v["statistic"]["says"].as_str().unwrap().contains("says nowhere which share"), "{v}");

    let c = measured_at(Some("p99"));
    let mean = demand("chat-model-b", &[("first-reply-within", "1s"), ("statistic", "mean")]);
    let r = bind(&mean, &c.catalogue(), None);
    assert_eq!(r.provisional_on, ["first-reply-within"], "{}", report_json(&r));
    let says = verdict(&r, "first-reply-within")["statistic"]["says"].as_str().unwrap().to_string();
    assert!(says.contains("promised at mean") && says.contains("never the worst case"), "{says}");
}

/// A row named as one that would bind keeps every promise at its
/// statistic: with chat-b-pd measured at p50, it is no longer named where
/// chat-a cannot keep `per-word-under: 23ms`.
///
/// Mutation, measured: naming any row whose sum holds (dropping the
/// `provisional_on` test in `bind`) names chat-model-b and fails this.
#[test]
fn a_row_at_a_lower_percentile_is_never_named_as_one_that_would_bind() {
    let d = demand("chat-model-a", &[("per-word-under", "23ms")]);
    let at_p95 = measured_at(Some("p95"));
    let r = bind(&d, &at_p95.catalogue(), None);
    assert!(!r.binds);
    assert_eq!(r.would_bind.as_deref(), Some("chat-model-b"), "{}", report_json(&r));
    let at_p50 = measured_at(Some("p50"));
    let r = bind(&d, &at_p50.catalogue(), None);
    assert!(!r.binds);
    assert_eq!(r.would_bind, None, "{}", report_json(&r));
}

/// `speed.statistic` is published beside `first-words-within`; a
/// measurement that states none leaves it unknown and says why.
///
/// Mutation, measured: not writing `speed.statistic` fails the first case;
/// publishing a default (`p95`) for an unstated statistic fails the second.
#[test]
fn the_statistic_is_published_beside_the_figure() {
    let c = measured_at(Some("p50"));
    let (rd, _) = compile(&c, "chat-b-pd");
    let row = publish(&c.catalogue(), &rd).remove(0);
    assert_eq!(row.speed["statistic"], json!("p50"), "{}", row.speed);
    assert_eq!(row.speed["first-words-within"]["provenance"]["statistic"], json!("p50"));

    let c = measured_at(None);
    let (rd, _) = compile(&c, "chat-b-pd");
    let row = publish(&c.catalogue(), &rd).remove(0);
    assert!(row.speed.get("statistic").is_none(), "{}", row.speed);
    assert_eq!(row.speed["first-words-within"]["provenance"]["statistic"], json!(null));
    assert!(row.unknown.contains(&"speed.statistic".to_string()));
    assert!(row.unknown_because["speed.statistic"].contains("does not say which share"), "{:?}", row.unknown_because);
}

/// A row served only by a research deployment is never bound, whatever its
/// figures say, and is never named as one that would bind
/// (`research::bindable`).
///
/// Mutation, measured: dropping the `bindable` test in `bind` binds
/// chat-model-b on its measured figures and fails the first assertion;
/// dropping it from the choice of measurement binds the row on the research
/// deployment's figures and fails the last.
#[test]
fn a_research_row_is_never_bound() {
    let c = figures(&[]);
    let dir = Utf8PathBuf::from(c.root.as_str());
    let engine = dir.join("engines/token-engine-b.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    assert!(text.contains("\nkind: released\n"));
    std::fs::write(&engine, text.replacen("\nkind: released\n", "\nkind: research\n", 1)).unwrap();
    let c = checked(&dir);
    let r = bind(&demand("chat-model-b", &[("first-reply-within", "1s")]), &c.catalogue(), None);
    assert!(!r.binds, "{}", report_json(&r));
    assert!(r.pessimistic["says"].as_str().unwrap().contains("served only by 'chat-b-pd'"), "{}", report_json(&r));
    let r = bind(&demand("chat-model-a", &[("per-word-under", "23ms")]), &c.catalogue(), None);
    assert_eq!(r.would_bind, None, "{}", report_json(&r));

    // Served also by a deployment that may be bound, the row is bound on
    // that one's figures — never on the research deployment's. chat-b-one
    // (chat-a's shape, on the released engine) is measured by nobody, so
    // every figure is unknown.
    let one = dir.join("deployments/chat-b-one");
    std::fs::create_dir_all(&one).unwrap();
    let chat_a = std::fs::read_to_string(dir.join("deployments/chat-a/deployment.yaml")).unwrap();
    std::fs::write(one.join("deployment.yaml"), chat_a.replace("chat-model-a", "chat-model-b")).unwrap();
    let catalog = dir.join("catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    let line = "        deployment: chat-b-pd\n";
    assert!(text.contains(line));
    let both = format!("{line}      - runtime: token-engine-a\n        deployment: chat-b-one\n");
    std::fs::write(&catalog, text.replacen(line, &both, 1)).unwrap();
    let c = checked(&dir);
    let r = bind(&demand("chat-model-b", &[("first-reply-within", "1s")]), &c.catalogue(), None);
    assert!(!r.binds, "{}", report_json(&r));
    assert!(r.pessimistic["says"].as_str().unwrap().contains("has no measurement"), "{}", report_json(&r));
}

/// `model-speed.statistic` is written as its own list (foundation F-D2: the
/// `&statistic` anchor comes later in the file): it holds the same words as
/// `measurement.statistic`, and every one is a percentile the comparison
/// reads, so a published row and its measurement say one thing.
///
/// Mutation, measured by reasoning: a word added to one list and not the
/// other (`p90` on `model-speed`) fails the first assertion; a word that is
/// no percentile (`mean`) fails the second.
#[test]
fn a_rows_statistic_and_a_measurements_take_the_same_percentiles() {
    let schema = schema();
    let words = |group: &str| -> Vec<String> {
        let f = schema.group(group).and_then(|g| g.fields.iter().find(|f| f.name == "statistic")).expect("a statistic field");
        match &f.ty {
            pact_schema::Ty::OneOf(w) => w.clone(),
            other => panic!("{group}.statistic is {other:?}"),
        }
    };
    assert_eq!(words("model-speed"), words("measurement"));
    for w in words("model-speed") {
        assert!(pact_loader::serving::exposure::quantile(&w).is_some(), "{w} is a percentile");
    }
}
