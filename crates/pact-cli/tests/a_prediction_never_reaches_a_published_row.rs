//! A prediction never reaches a published row (docs/101 §12 test 15 at the
//! planner's boundary: "publish a planner prediction as a figure" must fail;
//! plan §5 "predicted figures leaking into published rows").
//!
//! `pact plan --to` writes its draft — which carries `revision.predicted`
//! copied from another deployment's measurement — into a copy of
//! `tests/trees/serving-plan`, and the host writes its load beside it
//! (`pact demand --into`, so publish has a typical input to read a speed
//! at); the copy checks; `pact publish` of the draft publishes no speed (it
//! has no measurement of its own), names `speed.first-words-within`
//! unknown, and shows none of the predicted figures anywhere in its row.
//!
//! Mutation, measured: `pact plan --to` also writing the measurement it
//! predicted from as `measurements/<d>.yaml` (so publish reads it as this
//! deployment's) fails `the_drafts_predictions_are_never_published`.

mod serving_support;

use serving_support::*;

#[test]
fn the_drafts_predictions_are_never_published() {
    let dst = fresh("plan-publish");
    copy_tree(&tree("serving-plan"), &dst);
    let to = dst.join("deployments/chat-model-x");
    let demand = dst.join("demand.json");
    let r = plan(
        &dst,
        &["--demand", &demand.to_string_lossy(), "--cluster", "site-a", "--prefer", "cheapest", "--to", &to.to_string_lossy(), "--json"],
    );
    assert_eq!(r.code, 0, "{}", r.stderr);
    let draft = r.json()["draft"].as_str().unwrap().to_string();
    let doc = pact_doc::parse_yaml(&draft, camino::Utf8Path::new("deployment.yaml")).unwrap().to_json();
    let predicted = doc["revision"]["predicted"].as_object().expect("the draft predicts").clone();
    let figures: Vec<String> = predicted
        .values()
        .flat_map(|p| [p["low"].as_str().unwrap().to_string(), p["high"].as_str().unwrap().to_string()])
        .collect();
    assert!(!figures.is_empty());

    let load = run_in(
        None,
        &["demand", "examples/refund-desk", "--traces", "tests/trees/serving-demand/refund-desk-run.json", "--agent", "refund-desk", "--into", &to.to_string_lossy()],
    );
    assert_eq!(load.code, 0, "{}", load.stderr);
    let checked = check_with(&["--deny-warnings"], &dst);
    assert!(checked.ok, "{}", checked.stdout);

    let published = run_in(None, &["publish", &to.to_string_lossy(), "--json"]);
    assert_eq!(published.code, 0, "{}\n{}", published.stdout, published.stderr);
    let v = published.json();
    let row = &v["rows"][0];
    assert_eq!(row["model"], "chat-model-x");
    assert_eq!(row["speed"], serde_json::json!({}), "nothing measured, nothing published: {row}");
    assert!(
        row["unknown"].as_array().unwrap().iter().any(|u| u == "speed.first-words-within"),
        "{row}"
    );
    let text = serde_json::to_string(&v).unwrap();
    for f in &figures {
        assert!(!text.contains(&format!("\"{f}\"")), "the predicted {f} reached the published row:\n{text}");
    }
    let plain = run_in(None, &["publish", &to.to_string_lossy()]);
    for f in &figures {
        assert!(!plain.stdout.contains(f.as_str()), "the predicted {f} reached the patch:\n{}", plain.stdout);
    }
}
