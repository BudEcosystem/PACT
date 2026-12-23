//! `figures::publish` (docs/101 §5.2) on `tests/trees/serving-figures`
//! laid over `examples/serving`: the row chat-b-pd publishes for
//! chat-model-b. Every figure in the fixture is illustrative.

mod support;

use camino::Utf8PathBuf;
use pact_control::figures::PublishedRow;
use pact_control::figures::publish::publish;
use pact_loader::serving::Checked;
use serde_json::json;
use support::*;

/// How chat-model-b is reached on chat-b-pd and what callers are charged,
/// added to the copy's `catalog.yaml` unless it already says so (the row
/// lives in `catalog.yaml`, which an overlay tree does not replace).
fn with_row(dir: &Utf8PathBuf) {
    let file = dir.join("catalog.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    if text.contains("called-as: chat-b") {
        return;
    }
    let line = "        deployment: chat-b-pd\n";
    assert!(text.contains(line), "the worked catalogue serves chat-model-b by chat-b-pd");
    let row = "        deployment: chat-b-pd\n        called-as: chat-b\n        serves: [chat]\n    cost:\n      \
               input-per-mtok: 0.40 USD\n      output-per-mtok: 1.20 USD\n      cache-read-per-mtok: 0.10 USD\n";
    std::fs::write(&file, text.replacen(line, row, 1)).unwrap();
}

/// The figures tree, the row added, then each `(file, from, to)` edit.
fn figures(changes: &[(&str, &str, &str)]) -> Checked {
    let dir = overlay("serving-figures", &[]);
    with_row(&dir);
    for (file, from, to) in changes {
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if from.is_empty() {
            std::fs::write(&path, to).unwrap();
            continue;
        }
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
    }
    checked(&dir)
}

fn row_of(c: &Checked, deployment: &str) -> PublishedRow {
    let (rd, _) = compile(c, deployment);
    let rows = publish(&c.catalogue(), &rd);
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows.into_iter().next().unwrap()
}

/// The fixture checks clean, and every figure it publishes names the
/// measurement, its harness, its sample size and (phase 6, D12) the share
/// of requests it holds for.
///
/// Mutation, measured: publishing the measurement's own `provenance.source`
/// in place of its file fails the `source` assertion; leaving `statistic`
/// off the provenance fails it too.
#[test]
fn every_figure_names_its_measurement() {
    let c = figures(&[]);
    assert!(!c.diags.has_errors() && c.diags.warning_count() == 0, "{}", c.diags.render());
    let row = row_of(&c, "chat-b-pd");
    let provenance = json!({
        "source": "measurements/chat-b-pd.yaml",
        "harness": "a closed-loop replay of recorded prompts, sixteen in flight (illustrative)",
        "sample-size": 800,
        "date": "2026-12-10",
        "statistic": "p95",
    });
    assert_eq!(row.speed["first-words-within"], json!({"value": "440ms", "provenance": provenance}));
    assert_eq!(row.capabilities["context-window"], json!({"value": "32768", "provenance": provenance}));
    assert!(row.refusals.is_empty(), "{:?}", row.refusals);
}

/// What a caller is told: the deployment, the name it calls the model by,
/// the kinds of call it answers, the engine; never the address, which is the
/// runtime's.
#[test]
fn served_by_says_how_it_is_reached() {
    let row = row_of(&figures(&[]), "chat-b-pd");
    assert_eq!(
        row.served_by,
        json!({"runtime": "token-engine-b", "deployment": "chat-b-pd", "called-as": "chat-b", "serves": ["chat"]})
    );
    assert!(row.unknown.contains(&"served-by.endpoint".to_string()));
    assert_eq!(row.capabilities["tool-calling"], json!("none"), "neither pool reads tool calls");
}

/// `first-words-within` is read at the load's typical input; past the
/// longest input measured it is unknown, never extrapolated.
///
/// Mutation, measured: extrapolating the last segment publishes a figure
/// for 40000 and fails the `unknown` assertion.
#[test]
fn a_typical_input_past_the_measured_lengths_is_unknown() {
    let c = figures(&[(
        "deployments/chat-b-pd/deployment.yaml",
        "in: {text-tokens: {typical: 3900, at-most: 32000}}",
        "in: {text-tokens: {typical: 40000, at-most: 64000}}",
    )]);
    let row = row_of(&c, "chat-b-pd");
    assert!(row.speed.get("first-words-within").is_none(), "{}", row.speed);
    assert!(row.unknown.contains(&"speed.first-words-within".to_string()));
}

/// A measurement with no harness publishes nothing, and says so.
///
/// Mutation, measured: publishing when only `sample-size` is written fails
/// both assertions.
#[test]
fn a_measurement_with_no_harness_publishes_nothing() {
    let c = figures(&[(
        "measurements/chat-b-pd.yaml",
        "  harness: a closed-loop replay of recorded prompts, sixteen in flight (illustrative)\n",
        "",
    )]);
    let row = row_of(&c, "chat-b-pd");
    assert!(row.speed.get("first-words-within").is_none());
    assert!(row.capabilities.get("context-window").is_none());
    assert!(row.cost_to_serve.is_none());
    assert_eq!(row.refusals.len(), 1);
    assert_eq!(row.refusals[0].rule, "serving/a-published-figure-with-no-measurement");
}

/// The planner's prediction is never published as a figure: with no
/// measurement, a predicted first reply leaves `first-words-within` unknown.
///
/// Mutation, measured: reading `revision.predicted.first-reply-within.high`
/// when no measurement publishes fails this test.
#[test]
fn a_prediction_is_never_published() {
    let c = figures(&[
        ("measurements/chat-b-pd.yaml", "", "provenance:\n  source: not measured yet\n"),
        (
            "deployments/chat-b-pd/deployment.yaml",
            "promises:\n",
            "revision:\n  predicted:\n    first-reply-within: {low: 300ms, high: 420ms, by: a roofline model (illustrative)}\npromises:\n",
        ),
    ]);
    let row = row_of(&c, "chat-b-pd");
    let text = row.to_json().to_string();
    assert!(!text.contains("420ms") && !text.contains("300ms"), "{text}");
    assert!(row.unknown.contains(&"speed.first-words-within".to_string()));
}

/// Without a measured window, the window as served is the neutral setting
/// every pool loading the model writes, the smallest of them.
///
/// Mutation, measured: taking the largest fails the value.
#[test]
fn the_window_as_served_falls_back_to_the_pools_setting() {
    let c = figures(&[("measurements/chat-b-pd.yaml", "served-window: 32768\n", "")]);
    let (mut rd, _) = compile(&c, "chat-b-pd");
    for (pool, window) in rd.pools.iter_mut().zip(["16384", "8192"]) {
        pool.engine.settings.push(pact_loader::serving::resolved::SettingNode {
            neutral: pact_control::figures::WINDOW_SETTING.to_string(),
            value: window.to_string(),
            ..Default::default()
        });
    }
    let row = publish(&c.catalogue(), &rd).remove(0);
    assert_eq!(row.capabilities["context-window"]["value"], json!("8192"));
    // One pool that does not say leaves it unknown.
    rd.pools[0].engine.settings.pop();
    let row = publish(&c.catalogue(), &rd).remove(0);
    assert!(row.unknown.contains(&"capabilities.context-window".to_string()));
}

/// The output is the same bytes every time.
#[test]
fn publishing_twice_gives_the_same_row() {
    let c = figures(&[]);
    let a = row_of(&c, "chat-b-pd").to_json().to_string();
    let b = row_of(&c, "chat-b-pd").to_json().to_string();
    assert_eq!(a, b);
}
