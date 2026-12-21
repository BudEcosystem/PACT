//! The checks of `pact_loader::serving::exposure` (docs/101 §4.11c, j, l,
//! m), each on `tests/trees/serving-figures` over `examples/serving` with
//! one line changed. The fixture checks clean; each change is refused under
//! its rule, in the file the author would fix. Every figure is
//! illustrative.

mod support;

use camino::Utf8PathBuf;
use pact_diag::Severity;
use pact_loader::serving::Checked;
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
    let dir = overlay("serving-figures", &[]);
    with_row(&dir);
    for (file, from, to) in changes {
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
    }
    checked(&dir)
}

/// The rules `c` said at `severity`, with the file each was said in.
fn said(c: &Checked, severity: Severity) -> Vec<(String, String)> {
    c.diags
        .items()
        .iter()
        .filter(|d| d.severity == severity)
        .map(|d| (d.rule.to_string(), d.span.file.as_str().rsplit_once("serving-figures").map_or_else(|| d.span.file.to_string(), |(_, f)| f.to_string())))
        .collect()
}

fn refused(changes: &[(&str, &str, &str)], rule: &str, file_ends: &str) {
    let c = figures(changes);
    let errors = said(&c, Severity::Error);
    assert!(
        errors.iter().any(|(r, f)| r == rule && f.ends_with(file_ends)),
        "expected {rule} in {file_ends}; said:\n{}",
        c.diags.render()
    );
}

#[test]
fn the_fixture_checks_clean() {
    let c = figures(&[]);
    assert!(c.diags.is_empty(), "{}", c.diags.render());
}

const DEPLOYMENT: &str = "deployments/chat-b-pd/deployment.yaml";
const CLUSTER: &str = "clusters/site-a/cluster.yaml";

/// Mutation, measured: holding `serves` to nothing (the check removed)
/// fails this test.
#[test]
fn a_row_serves_only_what_its_deployment_answers() {
    refused(&[("catalog.yaml", "        serves: [chat]\n", "        serves: [chat, embeddings]\n")], "serving/a-row-that-serves-what-its-deployment-does-not", "catalog.yaml");
}

/// Mutation, measured: `>=` in place of `>` refuses five fallbacks and
/// fails the clean half.
#[test]
fn a_class_falls_back_to_at_most_five_models() {
    let six = "falls-back-to: [chat-model-a, chat-model-c, moe-model-a, decision-model-a, vector-model-a, rank-model-a]";
    refused(&[(DEPLOYMENT, "falls-back-to: [chat-model-a]", six)], "serving/more-than-five-fallbacks", DEPLOYMENT);
    let five = "falls-back-to: [chat-model-a, chat-model-c, moe-model-a, decision-model-a, vector-model-a]";
    let c = figures(&[(DEPLOYMENT, "falls-back-to: [chat-model-a]", five)]);
    assert!(!said(&c, Severity::Error).iter().any(|(r, _)| r == "serving/more-than-five-fallbacks"));
}

/// Mutation, measured: letting a class fall back to a model the deployment
/// serves fails this test.
#[test]
fn a_class_never_falls_back_to_its_own_model() {
    refused(&[(DEPLOYMENT, "falls-back-to: [chat-model-a]", "falls-back-to: [chat-model-b]")], "serving/a-fallback-to-its-own-model", DEPLOYMENT);
}

/// Mutation, measured: reading `streams:` off the work that answers as
/// `nothing` lets the retry through and fails this test.
#[test]
fn a_streamed_answer_is_never_retried_after_its_first_word() {
    refused(
        &[(DEPLOYMENT, "retries: {at-most: 2, waits-at-most: 500ms}", "retries: {at-most: 2, waits-at-most: 500ms, after-first-word: yes}")],
        "serving/a-retry-after-the-first-word",
        DEPLOYMENT,
    );
}

/// Mutation, measured: skipping the key check fails the first case;
/// accepting a bare number as a price fails the third; accepting a figure
/// with no source fails the fifth.
#[test]
fn a_device_class_reads_its_figures() {
    refused(&[(CLUSTER, "      fp8: {value:", "      fp4: {value:")], "serving/a-device-figure-that-does-not-read", CLUSTER);
    refused(&[(CLUSTER, "\"700 W\"", "\"700\"")], "serving/a-device-figure-that-does-not-read", CLUSTER);
    refused(&[(CLUSTER, "\"2.50 USD\"", "\"2.50\"")], "loader/a-price-that-does-not-read", CLUSTER);
    refused(&[(CLUSTER, "      spot: {value:", "      hourly: {value:")], "loader/a-price-that-does-not-read", CLUSTER);
    refused(
        &[(CLUSTER, "power: {value: \"700 W\", provenance: {source: \"the device's data sheet, at most (illustrative)\"}}", "power: {value: \"700 W\"}")],
        "serving/a-device-figure-with-no-source",
        CLUSTER,
    );
    // `unknown` needs no source.
    let c = figures(&[(CLUSTER, "power: {value: \"700 W\", provenance: {source: \"the device's data sheet, at most (illustrative)\"}}", "power: {value: unknown}")]);
    assert!(said(&c, Severity::Error).is_empty(), "{}", c.diags.render());
}

/// Work that streams no tokens is never promised a token rate, as it is
/// never promised a gap between words (embed-items streams nothing).
///
/// Mutation, measured: accepting the rate where a work the caller hears
/// streams anything but tokens fails this test.
#[test]
fn a_token_rate_is_refused_on_work_that_streams_no_tokens() {
    let file = "deployments/embed-items/deployment.yaml";
    let c = figures(&[]);
    let text = std::fs::read_to_string(c.root.join(file)).unwrap();
    assert!(!text.contains("tokens-per-second-at-least"));
    let at = if text.contains("promises:\n") { "promises:\n" } else { "expects:\n" };
    let to = if at == "promises:\n" {
        "promises:\n  tokens-per-second-at-least: {per-stream: 20}\n".to_string()
    } else {
        "promises:\n  tokens-per-second-at-least: {per-stream: 20}\nexpects:\n".to_string()
    };
    refused(&[(file, at, &to)], "serving/a-promise-this-work-cannot-be-measured-by", file);
    // On a deployment that streams tokens it loads.
    let c = figures(&[(DEPLOYMENT, "promises:\n", "promises:\n  tokens-per-second-at-least: {per-stream: 20}\n")]);
    assert!(said(&c, Severity::Error).is_empty(), "{}", c.diags.render());
}

/// Mutation, measured: leaving `power-at-most` unread fails this test.
#[test]
fn power_is_promised_in_watts() {
    refused(&[(DEPLOYMENT, "promises:\n", "promises:\n  power-at-most: lots\n")], "serving/a-promise-that-does-not-read", DEPLOYMENT);
    let c = figures(&[(DEPLOYMENT, "promises:\n", "promises:\n  power-at-most: 12 kW\n")]);
    assert!(said(&c, Severity::Error).is_empty(), "{}", c.diags.render());
}

/// Mutation, measured: dropping the low-above-high comparison fails the
/// second case.
#[test]
fn a_prediction_reads_and_its_low_is_not_above_its_high() {
    let predicted = |body: &str| format!("revision:\n  predicted:\n{body}promises:\n");
    refused(&[(DEPLOYMENT, "promises:\n", &predicted("    first-words: {low: 1s, high: 2s, by: a model (illustrative)}\n"))], "serving/a-prediction-that-does-not-read", DEPLOYMENT);
    refused(&[(DEPLOYMENT, "promises:\n", &predicted("    per-word-under: {low: 40ms, high: 30ms, by: a model (illustrative)}\n"))], "serving/a-prediction-that-does-not-read", DEPLOYMENT);
    refused(&[(DEPLOYMENT, "promises:\n", &predicted("    tokens-per-second: {low: fast, high: \"40\", by: a model (illustrative)}\n"))], "serving/a-prediction-that-does-not-read", DEPLOYMENT);
    let c = figures(&[(DEPLOYMENT, "promises:\n", &predicted("    first-reply-within: {low: 900ms, high: 1s, by: a model (illustrative)}\n"))]);
    assert!(!said(&c, Severity::Error).iter().any(|(r, _)| r == "serving/a-prediction-that-does-not-read"), "{}", c.diags.render());
}

/// A measurement that publishes only the figures phase 3 adds is held to
/// naming how it was measured, as one publishing the older ones is.
///
/// Mutation, measured: skipping the check fails this test.
#[test]
fn a_figure_phase_three_adds_names_its_measurement_too() {
    let c = figures(&[]);
    let file = c.root.join("measurements/chat-b-pd.yaml");
    std::fs::write(&file, "provenance:\n  source: a run (illustrative)\nthroughput: {requests: 12}\n").unwrap();
    let c = checked(&c.root);
    assert!(said(&c, Severity::Error).iter().any(|(r, f)| r == "serving/a-published-figure-with-no-measurement" && f.ends_with("measurements/chat-b-pd.yaml")), "{}", c.diags.render());
}
