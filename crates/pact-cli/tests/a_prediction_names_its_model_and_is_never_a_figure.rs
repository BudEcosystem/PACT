//! A prediction names its model and is never a figure (docs/102 §7.5,
//! decision 6 of the phases 5-6 plan): every prediction a proposal carries
//! names one of the predictors `spec/serving-ir.yaml` lists, as
//! `<name>@<version>`, with its fidelity; it is a range, never a figure (no
//! value, no provenance); a prediction naming any other model is dropped;
//! and the document an accepted proposal lands as carries no prediction.
//!
//! Mutation, measured: `names_a_predictor` matching a predictor's name
//! without its version fails the library half; printing a prediction as a
//! figure (with a value and a provenance) fails the shape check. That
//! `propose` keeps only such predictions is held by the unit test
//! `optimise::propose::tests::a_prediction_of_no_listed_predictor_is_dropped`.

#[path = "pact_propose_fixture.rs"]
mod fixture;

use fixture::*;
use pact_ir::optimise::{self, Prediction};

#[test]
fn every_prediction_names_a_listed_predictor_and_is_a_range() {
    let f = fixture("predict");
    let out = proposals(&f, &["--minimise", "cost"]);
    let models: Vec<String> = pact_ir::ir::predictors().iter().map(|r| r.model()).collect();
    let mut seen = 0;
    for p in out["proposals"].as_array().unwrap() {
        for x in p["predicted"].as_array().unwrap() {
            seen += 1;
            let mut keys: Vec<&String> = x.as_object().unwrap().keys().collect();
            keys.sort();
            assert_eq!(keys, ["fidelity", "high", "low", "model", "term", "unit"], "a range, never a figure: {x:#}");
            assert!(models.contains(&x["model"].as_str().unwrap().to_string()), "{x:#} names a listed predictor");
            assert!(!x["fidelity"].as_str().unwrap().is_empty());
        }
    }
    assert!(seen > 0, "the fixture's free value is predicted: {out:#}");

    // What lands carries none of it.
    let p = proposal(&out, "raise-the-ceiling");
    let (dep, obs) = (f.dep(), f.obs());
    let run = propose(&[&dep, "--observed", &obs, "--accept", p["id"].as_str().unwrap(), "--head", &key_text(&p["base"]), "--json"]);
    let doc = run.json()["outcome"]["document"].as_str().unwrap().to_string();
    for m in &models {
        assert!(!doc.contains(m.as_str()), "the document names no predictor: {doc}");
    }
    assert!(!doc.contains("\"predicted\""), "{doc}");
}

#[test]
fn only_the_listed_predictors_predict() {
    let listed = pact_ir::ir::predictors();
    assert!(!listed.is_empty());
    let named = |model: &str| Prediction { term: "cost".into(), low: Some(1.0), high: Some(2.0), unit: "per hour".into(), model: model.into(), fidelity: "bound".into() };
    for r in &listed {
        assert!(optimise::names_a_predictor(&named(&r.model())));
    }
    assert!(!optimise::names_a_predictor(&named("a-guess@1")));
    assert!(!optimise::names_a_predictor(&named(&listed[0].name)), "a name without its version is not a model");
}
