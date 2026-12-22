//! A measurement's statistic is read (phase 6, D12; docs/102 §17.12): a
//! deployment measured at p50 publishes `speed.statistic: p50` beside
//! `first-words-within` and on every figure's provenance, never a p95; the
//! row patch reads back as a catalogue row, and once written into the
//! catalogue the checker warns that its p50 is below the p95 its deployment
//! promises (`serving/a-figure-at-a-lower-quantile-than-promised`); and
//! `pact demand --against` never keeps a p95 promise on its figures. On
//! `tests/trees/serving-figures` over `examples/serving`; every figure is
//! illustrative.
//!
//! Mutation, measured: dropping the percentile comparison
//! (`exposure::Coverage::of` answering `Covers` for any stated statistic)
//! fails `bound_at_p50_a_p95_promise_is_never_kept` and
//! `the_checker_warns_where_a_row_holds_at_less_than_is_promised`; not
//! writing `speed.statistic` fails
//! `published_at_p50_the_row_says_p50_and_reads_back_as_a_row`; leaving the
//! statistic on a figure's provenance in the patch fails it too (the
//! schema's `provenance` has no `statistic`); not running the checker's
//! rule fails `the_checker_warns_where_a_row_holds_at_less_than_is_promised`.

mod serving_support;

use serde_json::Value;
use serving_support::*;

const TRACE: &str = "tests/trees/serving-demand/refund-desk-run.json";

/// The figures tree over a copy of the worked catalogue, chat-b-pd measured
/// at `statistic`.
fn measured_at(statistic: &str) -> String {
    let dst = fresh("p50");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-figures"), &dst);
    let file = dst.join("measurements/chat-b-pd.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("statistic: p95\n"));
    std::fs::write(&file, text.replacen("statistic: p95\n", &format!("statistic: {statistic}\n"), 1)).unwrap();
    dst.to_string_lossy().into_owned()
}

/// How many diagnostics of `severity` a check gave.
fn said(o: &Outcome, severity: &str) -> usize {
    o.told.iter().filter(|(s, _)| s == severity).count()
}

/// Every `(path, provenance)` of a figure under `v`.
fn provenances(v: &Value, path: &str, out: &mut Vec<(String, Value)>) {
    if let Some(map) = v.as_object() {
        if map.contains_key("value") && map.contains_key("provenance") {
            out.push((path.to_string(), map["provenance"].clone()));
            return;
        }
        for (k, x) in map {
            provenances(x, &format!("{path}.{k}"), out);
        }
    }
}

/// The `speed:` block of the row patch `pact publish` prints for
/// chat-model-b, its lines as the patch writes them (four spaces deep).
fn speed_block(patch: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in patch.lines() {
        if line == "    speed:" {
            inside = true;
        } else if inside && !line.starts_with("      ") {
            break;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    assert!(!out.is_empty(), "the patch has a speed block:\n{patch}");
    out
}

#[test]
fn published_at_p50_the_row_says_p50_and_reads_back_as_a_row() {
    let root = measured_at("p50");
    let path = format!("{root}/deployments/chat-b-pd");
    let r = run_in(None, &["publish", &path, "--json"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let row = &r.json()["rows"][0];
    assert_eq!(row["speed"]["statistic"], "p50", "{row}");
    let mut found = Vec::new();
    provenances(row, "", &mut found);
    assert!(found.len() >= 2, "{found:?}");
    for (at, p) in &found {
        assert_eq!(p["statistic"], "p50", "{at}: never published as another statistic");
    }

    // The patch: `speed.statistic` once, and no provenance carrying it.
    let text = run_in(None, &["publish", &path]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    let speed = speed_block(&text.stdout);
    assert!(speed.contains("      statistic: \"p50\"\n"), "{speed}");
    assert_eq!(speed.matches("statistic").count(), 1, "{speed}");
    // Written into the catalogue's row, it reads as a row: nothing refused,
    // and only the warning that p50 is below what chat-b-pd promises.
    let catalog = format!("{root}/catalog.yaml");
    let cat = std::fs::read_to_string(&catalog).unwrap();
    assert!(cat.contains("  chat-model-b:\n"));
    std::fs::write(&catalog, cat.replacen("  chat-model-b:\n", &format!("  chat-model-b:\n{speed}"), 1)).unwrap();
    let checked = check(&root);
    assert_eq!(said(&checked, "error"), 0, "{}", checked.stdout);
    assert_eq!(checked.count("serving/a-figure-at-a-lower-quantile-than-promised"), 1, "{}", checked.stdout);
}

#[test]
fn the_checker_warns_where_a_row_holds_at_less_than_is_promised() {
    // The measurement says p50 and chat-b-pd promises its lengths of time at
    // p95: warned, at the measurement's line.
    let at_p50 = check(measured_at("p50"));
    assert_eq!(at_p50.count("serving/a-figure-at-a-lower-quantile-than-promised"), 1, "{}", at_p50.stdout);
    assert_eq!(at_p50.severity_of("serving/a-figure-at-a-lower-quantile-than-promised"), Some("warning"));
    assert!(at_p50.stdout.contains("hold at p50") && at_p50.stdout.contains("at p95"), "{}", at_p50.stdout);
    // At p95 or p99 the promise is kept: nothing to warn of.
    for at in ["p95", "p99"] {
        let c = check(measured_at(at));
        assert_eq!((said(&c, "error"), said(&c, "warning")), (0, 0), "{at}: {}", c.stdout);
    }
}

/// What decides is the deciding bound's verdicts: each says p50 was
/// measured and p95 promised, and none keeps its promise.
#[test]
fn bound_at_p50_a_p95_promise_is_never_kept() {
    for (at, keeps) in [("p50", false), ("p95", true)] {
        let root = measured_at(at);
        let v = run_json(&["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", &root, "--model", "chat-model-b"]);
        let bind = &v["demands"][0]["bind"];
        let deciding = if bind["pessimistic"]["decides"] == Value::Bool(true) { &bind["pessimistic"] } else { &bind["optimistic"] };
        let verdicts = deciding["verdicts"].as_object().expect("verdicts");
        assert!(!verdicts.is_empty(), "{bind}");
        for (word, verdict) in verdicts {
            assert_eq!(verdict["statistic"]["measured"], at, "{word}");
            assert_eq!(verdict["statistic"]["promised"], "p95", "{word}: an agent's limits with no `measured-at:` are a p95 promise");
            assert_eq!(verdict["statistic"]["keeps"], keeps, "{word}: {verdict}");
        }
        if !keeps {
            assert!(!bind["binds"].as_bool().unwrap() || bind["provisional"].as_bool().unwrap(), "never bound outright at p50: {bind}");
        }
    }
}

/// `pact demand` says why a binding is provisional, word by word: a figure
/// held at a lower statistic than promised is named with what was measured
/// and what promised (the deciding bound's `says`), apart from a promise
/// implied by `feel:`; the JSON carries the words under `provisional-on`
/// (integration, S9-R2).
///
/// Mutation, measured: printing the one `feel:` line for every provisional
/// verdict (as before) fails the text assertion; dropping `provisional-on`
/// from the JSON fails the JSON assertion.
#[test]
fn pact_demand_says_which_statistic_makes_a_verdict_provisional() {
    let root = measured_at("p50");
    let args = ["demand", "examples/refund-desk", "--traces", TRACE, "--agent", "refund-desk", "--against", &root, "--model", "chat-model-b"];
    let mut json_args = args.to_vec();
    json_args.push("--json");
    let bind = run_json(&json_args)["demands"][0]["bind"].clone();
    let on: Vec<&str> = bind["provisional-on"].as_array().expect("provisional-on").iter().filter_map(Value::as_str).collect();
    assert!(!on.is_empty(), "{bind}");
    let text = run_in(None, &args).stdout;
    for word in on {
        assert!(text.contains(&format!("provisional on: {word} — measured at p50, promised at p95")), "{word}:\n{text}");
    }
}
