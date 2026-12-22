//! Which statistic keeps a promise held at which, against the cases every port
//! replays: `tests/conformance/statistics.json` and the `speeds:` of
//! `spec/accept-when.yaml`.
//!
//! `exposure::Coverage` decides the statistic and gives the reason. The loader
//! reads an `accept-when:` line and leaves deciding it to whoever binds a model,
//! so the figure is compared here, in whole milliseconds as the schema counts
//! them, and only then is `Coverage` asked.
//!
//! Mutations, measured: `Coverage::of` answering `Covers` for a stated statistic
//! below the promise, and answering `Covers` for an unstated one, each fail both
//! tests.

use pact_diag::Span;
use pact_doc::{Node, Value as Written};
use pact_loader::accept;
use pact_loader::serving::exposure::Coverage;
use pact_schema::Ty;
use pact_schema::coerce::{self, Coerced};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn file(path: &str) -> String {
    let path = format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).expect(&path)
}

fn at() -> Span {
    Span::new("a case", 1, 1, 0, 0)
}

/// `{measured, promised}` to `{holds, coverage, says}`.
fn statistic(case: &Value) -> Value {
    let (measured, promised) = (
        case["measured"].as_str(),
        case["promised"].as_str().unwrap(),
    );
    let coverage = Coverage::of(measured, promised);
    json!({
        "holds": coverage.covers(),
        "coverage": match coverage {
            Coverage::Covers => "covers",
            Coverage::Below => "below",
            Coverage::Unstated => "unstated",
            Coverage::NotAPercentile => "not-a-percentile",
        },
        "says": coverage.says(measured, promised),
    })
}

fn milliseconds(written: &str) -> u64 {
    let node = Node::new(Written::Str(written.trim().to_string()), at());
    match coerce::check(&node, &Ty::Duration) {
        Some(Coerced::Duration(ms)) => ms,
        other => panic!("'{written}' is no length of time: {other:?}"),
    }
}

/// A length of time in seconds, as a refusal prints one: six digits, and no
/// trailing zeros. `None` where that needs a power of ten, which the loader never
/// writes and the other two ports hold to the same cases.
fn seconds(ms: u64) -> Option<String> {
    let whole = ms / 1000;
    let digits = if whole == 0 {
        0
    } else {
        whole.to_string().len()
    };
    let places = 6usize.checked_sub(digits)?;
    let fixed = format!("{:.places$}", ms as f64 / 1000.0);
    Some(if fixed.contains('.') {
        fixed
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        fixed
    })
}

/// `{written, value, statistic, measured-at}` to `{holds, says}`.
fn speed_line(
    written: &str,
    value: Option<&str>,
    measured: Option<&str>,
    promised: &str,
) -> Option<Value> {
    let line = accept::read(written, &BTreeMap::new(), &BTreeSet::new(), &at()).expect(written);
    assert_eq!(line.measure, "first-words-within", "{written}");
    let bar = milliseconds(
        written
            .trim_start_matches(|c| !matches!(c, '<' | '>' | '='))
            .trim_start_matches(['<', '>', '=']),
    );
    let Some(have) = value.map(milliseconds) else {
        return Some(
            json!({"holds": false, "says": format!("has no recorded speed, so `{written}` cannot be shown to hold")}),
        );
    };
    let inside = match line.op.as_str() {
        "<" => have < bar,
        "<=" => have <= bar,
        ">" => have > bar,
        ">=" => have >= bar,
        _ => have == bar,
    };
    if !inside {
        let shown = seconds(have)?;
        return Some(
            json!({"holds": false, "says": format!("has first-words-within {shown}, so `{written}` does not hold")}),
        );
    }
    let coverage = Coverage::of(measured, promised);
    Some(if coverage.covers() {
        json!({"holds": true, "says": ""})
    } else {
        json!({"holds": false, "says": format!("cannot be shown to keep `{written}` — {}", coverage.says(measured, promised))})
    })
}

#[test]
fn every_shared_case_of_a_statistic_is_decided_as_it_says() {
    let held: Value = serde_json::from_str(&file("tests/conformance/statistics.json")).unwrap();
    let mut wrong = Vec::new();
    let mut not_printed = Vec::new();
    for case in held["cases"].as_array().unwrap() {
        let asked = &case["case"];
        let got = match case["decider"].as_str().unwrap() {
            "statistic" => Some(statistic(asked)),
            "speed-line" => speed_line(
                asked["written"].as_str().unwrap(),
                asked["value"].as_str(),
                asked["statistic"].as_str(),
                asked["measured-at"].as_str().unwrap(),
            ),
            other => panic!("nothing here decides '{other}'"),
        };
        match got {
            None => not_printed.push(case["name"].as_str().unwrap()),
            Some(got) if got != case["expect"] => {
                wrong.push(format!(
                    "{}: expected {}, got {got}",
                    case["name"], case["expect"]
                ));
            }
            Some(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(not_printed, ["a very long wait is printed with its power"]);
}

#[test]
fn every_speed_in_the_accept_when_table_is_held_as_it_says() {
    let table = pact_doc::parse_yaml(
        &file("spec/accept-when.yaml"),
        camino::Utf8Path::new("accept-when.yaml"),
    )
    .unwrap();
    let rows = table.get("speeds").and_then(Node::as_list).unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let word = |key: &str| row.get(key).and_then(Node::as_str);
        let written = word("written").unwrap();
        let got = speed_line(
            written,
            word("value"),
            word("statistic"),
            word("measured-at").unwrap(),
        );
        let want = json!({"holds": word("holds") == Some("yes"), "says": word("says").unwrap()});
        assert_eq!(
            got,
            Some(want),
            "{written} because {}",
            word("because").unwrap()
        );
    }
}
