//! Doc 101 test 28 (docs/101 §5.2): a row's published price is what callers
//! are charged — the row's own `cost:`, carried as written — and the cost to
//! serve (devices × their price per hour ÷ the measured throughput) is a
//! report beside it, never the price. On `tests/trees/serving-figures`;
//! every figure is illustrative.
//!
//! Mutation, measured: publishing the cost to serve per million text tokens
//! as `cost.input-per-mtok` fails `the_price_is_the_rows_own`.

mod serving_support;

use serde_json::json;
use serving_support::*;

fn figures_tree() -> String {
    let dst = fresh("price");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-figures"), &dst);
    let catalog = dst.join("catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    if !text.contains("called-as: chat-b") {
        let row = "        deployment: chat-b-pd\n        called-as: chat-b\n        serves: [chat]\n    cost:\n      \
                   input-per-mtok: 0.40 USD\n      output-per-mtok: 1.20 USD\n      cache-read-per-mtok: 0.10 USD\n";
        std::fs::write(&catalog, text.replacen("        deployment: chat-b-pd\n", row, 1)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

#[test]
fn the_price_is_the_rows_own() {
    let root = figures_tree();
    let v = run_json(&["publish", &format!("{root}/deployments/chat-b-pd")]);
    let row = &v["rows"][0];
    assert_eq!(
        row["cost"],
        json!({"input-per-mtok": "0.40 USD", "output-per-mtok": "1.20 USD", "cache-read-per-mtok": "0.10 USD"})
    );
}

/// Four devices (two a pool at each floor) at 2.50 USD an hour, over 52,000
/// text tokens a second at sixteen in flight.
#[test]
fn the_cost_to_serve_is_a_report_beside_it() {
    let root = figures_tree();
    let v = run_json(&["publish", &format!("{root}/deployments/chat-b-pd")]);
    let report = &v["rows"][0]["cost-to-serve"];
    assert_eq!(report["per-hour"], "10 USD");
    assert_eq!(report["at-concurrency"], 16);
    assert_eq!(report["per-million"]["text-tokens"], "0.0534188 USD");
    assert!(report["says"].as_str().unwrap().contains("never the price"));
    let cost = v["rows"][0]["cost"].to_string();
    assert!(!cost.contains("0.0534188"), "the report is never the price: {cost}");
}

/// A row nobody priced publishes no price: unknown, never the cost to serve.
#[test]
fn an_unpriced_row_has_no_price() {
    let root = figures_tree();
    let catalog = format!("{root}/catalog.yaml");
    let text = std::fs::read_to_string(&catalog).unwrap();
    let priced = "    cost:\n      input-per-mtok: 0.40 USD\n      output-per-mtok: 1.20 USD\n      cache-read-per-mtok: 0.10 USD\n";
    assert!(text.contains(priced));
    std::fs::write(&catalog, text.replacen(priced, "", 1)).unwrap();
    let v = run_json(&["publish", &format!("{root}/deployments/chat-b-pd")]);
    let row = &v["rows"][0];
    assert_eq!(row["cost"], serde_json::Value::Null);
    assert!(row["unknown"].as_array().unwrap().iter().any(|u| u == "cost"));
    assert!(row["cost-to-serve"].is_object(), "the report is still made");
}
