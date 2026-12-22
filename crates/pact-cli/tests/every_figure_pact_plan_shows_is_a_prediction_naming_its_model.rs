//! Every figure `pact plan` shows is a prediction naming the model that
//! worked it out, `<predictor>@<version>`, and its fidelity — or a price
//! naming the record it was read from (docs/101 §11 phase 5: "every figure
//! a prediction with its model named"; plan D9). The predictors are the
//! rows of `spec/serving-ir.yaml` `predictors:`; nothing else predicts.
//! On `tests/trees/serving-plan`.
//!
//! Held three ways: each `predicted` entry of `--json` names a model of the
//! table with that row's fidelity, in seconds; each line of the text that
//! shows a length of time (outside the draft, whose promise lines are the
//! demand's own) names a predictor of the table, and each line that shows
//! money names the record it is from; and each `revision.predicted` entry of
//! the draft names its predictor under `by:` and is `grounded: no`.
//!
//! Mutations, measured: a prediction whose `model` is the bare predictor
//! name (no `@<version>`) fails `every_predicted_entry_names_a_model_of_the_table`;
//! the because line of a prediction written without its model fails
//! `every_length_of_time_in_the_text_names_its_predictor`; the draft's
//! `grounded` written `yes` fails `the_drafts_predictions_name_their_predictor_and_are_not_grounded`.

mod serving_support;

use serving_support::*;

const DEMAND: &str = "tests/trees/serving-plan/demand.json";

/// `(model, fidelity)` of each row of the predictors' table.
fn predictors() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(repo().join("spec/serving-ir.yaml")).unwrap();
    let doc = pact_doc::parse_yaml(&text, camino::Utf8Path::new("spec/serving-ir.yaml")).unwrap().to_json();
    doc["predictors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                format!("{}@{}", r["name"].as_str().unwrap(), r["version"]),
                r["fidelity"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// Whether `line` shows a length of time: a number followed by `ms` or `s`.
fn shows_a_length_of_time(line: &str) -> bool {
    let b = line.as_bytes();
    (0..b.len()).any(|i| {
        b[i].is_ascii_digit()
            && (line[i + 1..].starts_with("ms") || line[i + 1..].starts_with('s'))
            && !line[i + 1..].chars().nth(if line[i + 1..].starts_with("ms") { 2 } else { 1 }).is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

#[test]
fn every_predicted_entry_names_a_model_of_the_table() {
    let table = predictors();
    assert_eq!(table.len(), 2, "D9 names two predictors");
    for prefer in ["cheapest", "fastest", "balanced"] {
        let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--prefer", prefer, "--json"]).json();
        let mut seen = 0;
        for c in v["considered"].as_array().unwrap() {
            for p in c["predicted"].as_array().unwrap() {
                let pair = (p["model"].as_str().unwrap().to_string(), p["fidelity"].as_str().unwrap().to_string());
                assert!(table.contains(&pair), "{p} names no predictor of the table");
                assert_eq!(p["unit"], "s", "{p}");
                assert!(p["term"].as_str().unwrap().starts_with("latency:"), "{p}");
                seen += 1;
            }
        }
        assert!(seen > 0, "something was predicted");
    }
}

#[test]
fn every_length_of_time_in_the_text_names_its_predictor() {
    let models: Vec<String> = predictors().into_iter().map(|(m, _)| m).collect();
    for demand in [DEMAND, "tests/trees/serving-plan/demand-tight.json"] {
        let r = plan(tree("serving-plan"), &["--demand", demand]);
        let before_the_draft = r.stdout.split("\nThe draft").next().unwrap();
        let mut figures = 0;
        for line in before_the_draft.lines() {
            if shows_a_length_of_time(line) {
                figures += 1;
                assert!(models.iter().any(|m| line.contains(m.as_str())), "a length of time with no predictor named:\n{line}");
            }
            if line.contains(" USD") {
                assert!(line.contains("from the record of '") || line.contains("lost to "), "money with no record named:\n{line}");
            }
        }
        assert!(figures > 5, "the text shows predicted figures:\n{}", r.stdout);
    }
}

#[test]
fn the_drafts_predictions_name_their_predictor_and_are_not_grounded() {
    let models: Vec<String> = predictors().into_iter().map(|(m, _)| m).collect();
    // On site A at the cheapest, the winner is measured elsewhere, so its
    // draft writes predictions with both ends.
    let v = plan(tree("serving-plan"), &["--demand", DEMAND, "--cluster", "site-a", "--prefer", "cheapest", "--json"]).json();
    let draft = v["draft"].as_str().unwrap();
    let doc = pact_doc::parse_yaml(draft, camino::Utf8Path::new("deployment.yaml")).unwrap().to_json();
    let predicted = doc["revision"]["predicted"].as_object().expect("predictions in the draft");
    assert!(!predicted.is_empty(), "{draft}");
    for (word, p) in predicted {
        assert!(models.contains(&p["by"].as_str().unwrap().to_string()), "{word}: {p}");
        assert_eq!(p["grounded"], "no", "{word}: a prediction is never grounded in this deployment");
    }
    let source = doc["decided"]["uses"]["source"].as_str().unwrap();
    for m in &models {
        assert!(source.contains(m.as_str()), "the choice names its predictors: {source}");
    }
}
