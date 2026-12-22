//! The cases every port binds on: `tests/conformance/bindings.json`, replayed
//! through `figures::bind::bind` and compared with the whole report
//! `figures::report_json` prints, in its order. The Python and TypeScript ports
//! are held to the same cases by
//! `adapters/python/tests/test_every_port_binds_a_measured_row_the_same_way.py`.
//!
//! A case's catalogue is `over` with `tests/trees/<tree>` laid over it and each
//! edit applied; it checks clean, or is refused under exactly the rules
//! `refused-by` names. The reuse a case hands the other ports is this crate's own
//! word and reason for every deployment measured.

mod support;

use std::collections::BTreeMap;

use camino::Utf8PathBuf;
use pact_control::demand::{Demand, RequestShape, Spread, Turns};
use pact_control::figures::bind::{bind, revision_of};
use pact_control::figures::curve::{Curve, seconds_text};
use pact_control::figures::{PrefixReuse, prefix_reuse, report_json};
use pact_diag::Severity;
use pact_loader::serving::{Catalogue, Checked, resolve, resolved};
use serde_json::{Value, json};
use support::*;

fn cases() -> Vec<Value> {
    let text = std::fs::read_to_string(repo().join("tests/conformance/bindings.json")).unwrap();
    let held: Value = serde_json::from_str(&text).unwrap();
    held["cases"].as_array().unwrap().clone()
}

/// The case's catalogue, in a folder of its own.
fn tree(case: &Value) -> Utf8PathBuf {
    let dir = fresh("binding");
    let over = case["over"].as_str().unwrap();
    if !over.is_empty() {
        copy_tree(&repo().join(over), &dir);
    }
    copy_tree(&repo().join("tests/trees").join(case["tree"].as_str().unwrap()), &dir);
    for edit in case["edits"].as_array().unwrap() {
        let [file, find, replace] = ["file", "find", "replace"].map(|k| edit[k].as_str().unwrap());
        let path = dir.join(file);
        if find.is_empty() {
            assert!(!path.exists(), "{file} is there already, and an edit would write over it");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, replace).unwrap();
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(text.matches(find).count(), 1, "{file} holds {find:?} once");
        std::fs::write(&path, text.replacen(find, replace, 1)).unwrap();
    }
    Utf8PathBuf::from_path_buf(dir).unwrap()
}

fn spread(v: &Value) -> Spread {
    let figure = |k: &str| v[k].as_f64().unwrap_or_else(|| panic!("`{k}` of {v}"));
    Spread {
        at_least: figure("at-least"),
        typical: figure("typical"),
        p95: figure("p95"),
        at_most: figure("at-most"),
        samples: v["samples"].as_u64().unwrap(),
    }
}

/// The demand `v` prints; [`Demand::to_json`] of it is `v` again.
fn demand(v: &Value) -> Demand {
    let text = |k: &str| v[k].as_str().map(str::to_string);
    let some = |v: &Value| (!v.is_null()).then(|| spread(v));
    let d = Demand {
        workspace: text("workspace").unwrap(),
        agent: text("agent"),
        model: text("model").unwrap(),
        promises: serde_json::from_value(v["promises"].clone()).unwrap(),
        implied: serde_json::from_value(v["implied"].clone()).unwrap(),
        requests: v["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| RequestShape {
                share: r["share"].as_f64().unwrap(),
                input: spread(&r["in"]),
                output: spread(&r["out"]),
                images: some(&r["images"]),
                audio_seconds: some(&r["audio-seconds"]),
            })
            .collect(),
        turns: (!v["turns"].is_null()).then(|| Turns {
            per_session: spread(&v["turns"]["per-session"]),
            gap_seconds: spread(&v["turns"]["gap-seconds"]),
        }),
        reuse: some(&v["reuse"]),
        volume: text("volume").unwrap(),
        ..Demand::default()
    };
    assert_eq!(&d.to_json(), v, "a demand as `pact demand --json` prints one");
    d
}

/// This crate's word, reason and revision for every deployment the catalogue has a
/// measurement of. One that does not resolve is `none`, as the binding says it.
fn reuse(cat: &Catalogue) -> Value {
    let merged = resolve::merged(cat);
    let said: BTreeMap<String, Value> = cat
        .measurements()
        .into_iter()
        .flatten()
        .map(|(name, _)| {
            let m = merged.iter().find(|m| !m.is_fixture && m.name == *name).unwrap();
            let (word, because) = resolved::resolve(cat, m, None).map_or_else(
                |_| (PrefixReuse::None, format!("'{name}' does not resolve, so no reuse is counted on")),
                |rd| prefix_reuse(&rd),
            );
            let mut said = json!({"reuse": word.word(), "because": because});
            if let Some(spec) = revision_of(cat, name) {
                said["revision"] = json!(spec);
            }
            (name.clone(), said)
        })
        .collect();
    json!(said)
}

/// The rules the checker refuses the catalogue under, each once, sorted.
fn refused_by(c: &Checked) -> Vec<&'static str> {
    let mut rules: Vec<_> = c.diags.items().iter().filter(|d| d.severity == Severity::Error).map(|d| d.rule).collect();
    rules.sort_unstable();
    rules.dedup();
    rules
}

/// The case's report, this crate's reuse, and the rules its tree is refused under
/// (none for a catalogue written out, which no checker reads).
fn asked(case: &Value) -> (Value, Value, Vec<&'static str>) {
    let ask = |cat: &Catalogue| (report_json(&bind(&demand(&case["demand"]), cat, case["row"].as_str())), reuse(cat));
    if let Some(written) = case.get("catalogue") {
        let schema = schema();
        let root = pact_doc::parse_yaml(&written.to_string(), "catalogue.json".into()).unwrap();
        let (report, said) = ask(&Catalogue::new(&root, &schema));
        return (report, said, Vec::new());
    }
    let c = checked(&tree(case));
    let (report, said) = ask(&c.catalogue());
    (report, said, refused_by(&c))
}

/// Mutations, measured: a curve that goes on past its longest input fails "a prompt
/// longer than the longest one measured"; deciding on the optimistic bound whatever the
/// reuse fails "reuse that may not happen is not counted on"; reading a measurement with
/// no harness fails "a measurement that names no harness"; an unstated statistic that
/// keeps a promise fails "figures that state no statistic"; attaching a measurement by the
/// deployment's name alone fails "a measurement taken at another revision".
#[test]
fn every_case_binds_as_it_says() {
    let mut wrong = Vec::new();
    for held in cases() {
        let (name, case) = (held["name"].as_str().unwrap(), &held["case"]);
        let (report, said, refused) = asked(case);
        let wanted: Vec<&str> = case["refused-by"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if refused != wanted {
            wrong.push(format!("{name}: refused by {refused:?}"));
        }
        if said != case["reuse"] {
            wrong.push(format!("{name}: reuse is\n{said:#}"));
        }
        // As text, so the order of the keys is held too.
        let [printed, expected] = [&report, &held["expect"]].map(Value::to_string);
        if printed != expected {
            wrong.push(format!("{name}: the report is\n{report:#}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// The measurement of a case with one of its two tables taken out: nothing is summed,
/// and every promise written is refused. The report's sentence is not held here, since it
/// says no harness is named and one is; the other ports leave it out the same way.
///
/// Mutation, measured: reading a missing table as an empty sum fails it.
#[test]
fn one_table_is_no_figure() {
    let held = cases().into_iter().find(|c| c["name"] == "a parser anybody may use lifts the gate").unwrap();
    for table in ["input-seconds", "output-per-second"] {
        let mut case = held["case"].clone();
        case["catalogue"]["measurements"]["far"].as_object_mut().unwrap().remove(table).unwrap();
        let (report, _, _) = asked(&case);
        assert_eq!(report["binds"], json!(false), "{report:#}");
        assert_eq!(report["refused-on"], json!(["first-reply-within"]));
        assert_eq!(report["pessimistic"]["first-reply"], json!("unknown"));
        assert_eq!(report["pessimistic"]["run"], json!("unknown"));
    }
}

/// Tables as a file may write them, each with its figure at 1000 tokens, or `None` where
/// no curve is read at all: the rows of `TABLES` in the other ports' test.
#[test]
fn a_table_reads_as_points_or_not_at_all() {
    for (written, at) in [
        (json!({"4000": 0.5, "1000": 0.25}), Some(0.25)),
        (json!({" 1000 ": " .5 ", "+2000": "1e-1"}), Some(0.5)),
        (json!({"1000": 0}), Some(0.0)),
        (json!({}), None),
        (json!({"1000": 1, "2000": "unknown"}), None),
        (json!({"1000": "1_0"}), None),
        (json!({"1000": "0x10"}), None),
        (json!({"1000": ""}), None),
        (json!({"1000": -0.1}), None),
        (json!({"1000": "1e999"}), None),
        (json!({"1000": [1]}), None),
        (json!({"1e3": 1}), None),
        (json!({"1000": 0.25, "01000": 0.5}), None),
        (json!({"-5": 1}), None),
        (json!({"18446744073709551616": 1}), None),
    ] {
        let node = pact_doc::parse_yaml(&written.to_string(), "table.json".into()).unwrap();
        assert_eq!(Curve::read(Some(&node)).and_then(|c| c.at(1000.0)), at, "{written}");
    }
}

/// The lengths of time the other ports are held to, in the same words
/// (`WRITTEN` of their test).
#[test]
fn a_length_of_time_is_written_one_way() {
    for (seconds, written) in [
        (0.0, "0ms"),
        (0.000_000_4, "0ms"),
        (0.000_000_5, "1ms"),
        (0.000_002_5, "1ms"),
        (0.02, "20ms"),
        (0.020_000_000_1, "20ms"),
        (0.020_001, "21ms"),
        (0.9999, "1s"),
        (1.0, "1s"),
        (1.05, "1.05s"),
        (10.0, "10s"),
        (17.3851, "17.386s"),
        (120.0, "120s"),
        (1e12, "1000000000000s"),
        (1e30, "18446744073709551.615s"),
        (f64::INFINITY, "18446744073709551.615s"),
    ] {
        assert_eq!(seconds_text(seconds), written, "{seconds}");
    }
}
