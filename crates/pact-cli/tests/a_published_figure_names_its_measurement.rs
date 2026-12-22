//! Doc 101 test 15 (docs/101 §5.2): every figure `pact publish` prints names
//! the measurement it came from — its file, harness and sample size — or is
//! left out as unknown; a measurement that does not say how it was
//! measured publishes nothing and is refused; and a planner's prediction is
//! never published as a figure. On `tests/trees/serving-figures` over
//! `examples/serving`; every figure is illustrative.
//!
//! Mutation, measured: publishing `revision.predicted.first-reply-within`
//! as `first-words-within` when no measurement publishes fails
//! `a_prediction_is_never_published_as_a_figure`; publishing a measurement
//! with no harness fails `a_measurement_that_does_not_say_how_publishes_nothing`;
//! publishing from a measurement the checker refuses (its file not an input
//! of `pact publish`) fails `a_measurement_the_checker_refuses_publishes_nothing`;
//! reading a blank harness as one fails `a_blank_harness_names_no_harness`.

mod serving_support;

use serde_json::Value;
use serving_support::*;

/// The figures tree over a copy of the worked catalogue, chat-model-b's row
/// saying how it is reached and priced, then each edit.
fn figures_tree(changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh("figures");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-figures"), &dst);
    let catalog = dst.join("catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    if !text.contains("called-as: chat-b") {
        let row = "        deployment: chat-b-pd\n        called-as: chat-b\n        serves: [chat]\n    cost:\n      \
                   input-per-mtok: 0.40 USD\n      output-per-mtok: 1.20 USD\n      cache-read-per-mtok: 0.10 USD\n";
        std::fs::write(&catalog, text.replacen("        deployment: chat-b-pd\n", row, 1)).unwrap();
    }
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

fn publish(root: &str) -> Run {
    run_in(None, &["publish", &format!("{root}/deployments/chat-b-pd"), "--json"])
}

/// Every figure under `v` (an object with a `value`), with its path.
fn figures(v: &Value, path: &str, out: &mut Vec<(String, Value)>) {
    if let Some(map) = v.as_object() {
        if map.contains_key("value") && map.contains_key("provenance") {
            out.push((path.to_string(), v.clone()));
            return;
        }
        for (k, x) in map {
            figures(x, &format!("{path}.{k}"), out);
        }
    }
}

#[test]
fn every_published_figure_names_its_harness_and_sample_size() {
    let root = figures_tree(&[]);
    let r = publish(&root);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let row = &r.json()["rows"][0];
    let mut found = Vec::new();
    figures(&row["capabilities"], "capabilities", &mut found);
    figures(&row["speed"], "speed", &mut found);
    let paths: Vec<&str> = found.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["capabilities.context-window", "speed.first-words-within"]);
    for (path, f) in &found {
        let p = &f["provenance"];
        assert_eq!(p["source"], "measurements/chat-b-pd.yaml", "{path}");
        assert!(p["harness"].as_str().is_some_and(|h| !h.is_empty()), "{path}");
        assert_eq!(p["sample-size"], 800, "{path}");
    }
    assert_eq!(row["speed"]["first-words-within"]["value"], "440ms");
}

#[test]
fn a_measurement_that_does_not_say_how_publishes_nothing() {
    let root = figures_tree(&[(
        "measurements/chat-b-pd.yaml",
        "  harness: a closed-loop replay of recorded prompts, sixteen in flight (illustrative)\n",
        "",
    )]);
    let r = publish(&root);
    assert_eq!(r.code, 1, "{}\n{}", r.stdout, r.stderr);
    assert!(r.count("serving/a-published-figure-with-no-measurement") >= 1, "{}", r.stderr);
    // The deployment itself compiles: the row is printed, with nothing of
    // the measurement in it, and the refusal beside it.
    let row = &r.json()["rows"][0];
    assert!(row["speed"].get("first-words-within").is_none());
    assert!(row["capabilities"].get("context-window").is_none());
    assert_eq!(row["cost-to-serve"], Value::Null);
    assert_eq!(row["refusals"][0]["rule"], "serving/a-published-figure-with-no-measurement");
}

#[test]
fn a_prediction_is_never_published_as_a_figure() {
    let root = figures_tree(&[(
        "deployments/chat-b-pd/deployment.yaml",
        "promises:\n",
        "revision:\n  predicted:\n    first-reply-within: {low: 300ms, high: 420ms, by: a roofline model (illustrative)}\npromises:\n",
    )]);
    std::fs::write(format!("{root}/measurements/chat-b-pd.yaml"), "provenance:\n  source: not measured yet\n").unwrap();
    let r = publish(&root);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.stdout.contains("420ms") && !r.stdout.contains("300ms"), "{}", r.stdout);
    let row = &r.json()["rows"][0];
    assert!(row["unknown"].as_array().unwrap().iter().any(|u| u == "speed.first-words-within"));
}

/// A measurement whose sample size is below the floor, or whose statistic is
/// not one, is refused by the checker: publishing from it is refused too,
/// and nothing of it is printed.
#[test]
fn a_measurement_the_checker_refuses_publishes_nothing() {
    for (from, to) in [("  sample-size: 800\n", "  sample-size: 0\n"), ("statistic: p95\n", "statistic: mean\n")] {
        let root = figures_tree(&[("measurements/chat-b-pd.yaml", from, to)]);
        let r = publish(&root);
        assert_eq!(r.code, 1, "{to}: {}\n{}", r.stdout, r.stderr);
        assert!(r.stderr.contains("measurements/chat-b-pd.yaml"), "{to}: {}", r.stderr);
        assert!(r.stdout.is_empty(), "{to}: nothing published: {}", r.stdout);
    }
}

/// `harness: ""` names no harness, at check and at publish.
#[test]
fn a_blank_harness_names_no_harness() {
    let root = figures_tree(&[(
        "measurements/chat-b-pd.yaml",
        "  harness: a closed-loop replay of recorded prompts, sixteen in flight (illustrative)\n",
        "  harness: \"\"\n",
    )]);
    let checked = run_in(None, &["check", &root]);
    assert!(checked.stdout.contains("harness"), "{}", checked.stdout);
    assert_ne!(checked.code, 0, "{}", checked.stdout);
    assert_eq!(publish(&root).code, 1);
}

/// One input length written twice: nothing says which of the two figures was
/// measured, so neither is published (docs/102 §17.15).
///
/// Mutation, measured: `rows::figures_read` never asking whether a length was
/// written before leaves the check clean and fails this.
#[test]
fn a_length_written_twice_is_refused() {
    let root = figures_tree(&[("measurements/chat-b-pd.yaml", "  \"1000\": 0.15\n", "  \"1000\": 0.15\n  \"01000\": 0.3\n")]);
    let checked = run_in(None, &["check", &root]);
    assert_ne!(checked.code, 0, "{}", checked.stdout);
    assert_eq!(checked.stdout.matches("serving/a-published-figure-that-does-not-read").count(), 1, "{}", checked.stdout);
    assert!(checked.stdout.contains("'1000'") && checked.stdout.contains("01000"), "{}", checked.stdout);
    assert_eq!(publish(&root).code, 1);
}
