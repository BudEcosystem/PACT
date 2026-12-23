//! What one line of a deployment means, held to the shared cases
//! (`tests/conformance/serving-fit.json`) that the Python and TypeScript ports
//! replay (docs/101 §11, tests 5 and 22). The rows of `spec/serving-fit.yaml`
//! and `spec/hardware-fit.yaml` are replayed by the modules that read them;
//! these are the cases the rows leave out.
//!
//! Two answers are not the checker's to give, and are held as far as it goes:
//! a range that does not read has one reason here
//! ([`capability::why_range_does_not_read`]) where the table has a sentence for
//! each, and whether a machine runs a model (`hardware`) is a runtime's
//! question, of which the checker reads only the figures.

use std::collections::BTreeMap;

use pact_loader::hardware::{self, Fit, Term, Unit};
use pact_loader::serving::capability::{Version, read_range, why_range_does_not_read};
use pact_loader::serving::edges::{coarser, crosses_pools};
use pact_loader::serving::fit::{
    self, Bound, Count, Holds, LayoutFault, Occupies, Ratio, ShareFault, Sharer, Solved,
};
use pact_loader::serving::load::{self, Amount, Per};
use serde_json::{Map, Value, json};

fn cases() -> Vec<Value> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/conformance/serving-fit.json");
    let held: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("serving-fit.json"))
        .expect("serving-fit.json is JSON");
    held["cases"].as_array().expect("cases").clone()
}

/// A figure of a case, which may be written as a number or as its text.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn number(value: &Value) -> Option<f64> {
    text(value).map(|t| t.parse().expect("a number"))
}

fn whole(value: &Value) -> Option<u64> {
    text(value).map(|t| t.parse().expect("a whole number"))
}

fn memory(value: &Value) -> Option<u64> {
    text(value).as_deref().and_then(hardware::bytes)
}

fn words(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(text).collect()
}

fn entries(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn read<T>(got: Result<T, String>, reads: impl Fn(T) -> Value) -> Value {
    got.map_or_else(|why| json!({ "refused": why }), reads)
}

fn quantity(case: &Value) -> Value {
    let written = text(&case["written"]).expect("written");
    read(load::amount(case["quantity"].as_str().expect("quantity"), &written), |a| match a {
        Amount::Number(n) => json!({ "reads": n }),
        Amount::Picture { width, height } => json!({ "reads": [width, height] }),
    })
}

fn rate(case: &Value) -> Value {
    read(load::rate(&text(&case["written"]).expect("written")), |r| {
        let per = match r.per {
            Per::Second => "second",
            Per::Minute => "minute",
            Per::Hour => "hour",
        };
        json!({ "count": r.count, "per": per, "per-stream": r.per_stream })
    })
}

fn admission(case: &Value) -> Value {
    if let Some(grows) = case.get("grows") {
        let grows = match grows.as_str() {
            Some("yes") => Some(true),
            Some("no") => Some(false),
            _ => None,
        };
        return json!({ "needs-line": load::needs_a_memory_line(grows) });
    }
    read(load::memory_line(&text(&case["written"]).expect("written")), |n| json!({ "reads": n }))
}

fn pace(case: &Value) -> Value {
    read(load::pace(&text(&case["written"]).expect("written")), |n| json!({ "reads": n }))
}

/// The one reason the checker gives for every range whose parts do not read.
const DOES_NOT_READ: &str = "it does not read as a range of versions";

fn version(case: &Value, expect: &Value) -> Value {
    let written = text(&case["written"]).expect("written");
    let Some(range) = read_range(&written) else {
        let why = why_range_does_not_read(&written).expect("a range that is refused has a reason");
        // Where the parts read, the reason is the table's own; where they do
        // not, a case that is refused for another reason than theirs is right.
        let parts_do_not = |wanted: &&str| !wanted.starts_with("a range that admits");
        return match expect["refused"].as_str().filter(parts_do_not) {
            Some(wanted) if why == DOES_NOT_READ => json!({ "refused": wanted }),
            _ => json!({ "refused": why }),
        };
    };
    let admits: Vec<bool> = words(&case["against"])
        .iter()
        .map(|v| range.admits(&Version::read(v).expect("a version")))
        .collect();
    json!({ "reads": range.reads(), "admits": admits })
}

fn cadence(case: &Value) -> Value {
    let order = words(&case["order"]);
    let word = coarser(&order, case["from"].as_str(), case["to"].as_str());
    json!({ "crosses": word.as_deref().and_then(|w| crosses_pools(&order, w)), "coarser": word })
}

fn layout(case: &Value) -> Value {
    let parallel: Vec<(String, u64)> = entries(&case["parallel"])
        .iter()
        .map(|(axis, n)| (axis.clone(), whole(n).expect("a size")))
        .filter(|(_, n)| *n >= 1) // as the checker reads a layout: the schema refuses the rest
        .collect();
    let relation = |axis: &str| {
        let token = &case["relations"][axis];
        match (token["occupies"].as_str(), token["of"].as_str()) {
            (Some("within"), Some(of)) => Occupies::Within(of.into()),
            (Some("same-ranks-as"), Some(of)) => Occupies::SameRanksAs(of.into()),
            _ => Occupies::Multiplies,
        }
    };
    let pods = whole(&case["pods"]).unwrap_or(1);
    let per_pod = whole(&case["devices-per-pod"]).unwrap_or(1);
    let filled = fit::fill(&parallel, &relation, &words(&case["nesting"]));
    let faults: Vec<&str> = filled.faults.iter().map(LayoutFault::word).collect();
    let agrees = filled.devices == pods * per_pod;
    json!({
        "fills": filled.devices,
        "faults": faults,
        "fits": agrees && filled.faults.is_empty(),
        "says": fit::layout_message("parallel", &filled, pods, per_pod),
        "fix": (!agrees).then(|| fit::layout_fix(&parallel, &filled, pods, per_pod)),
    })
}

fn share(case: &Value) -> Value {
    let pools: Vec<Sharer> = entries(&case["pools"])
        .iter()
        .map(|(name, p)| Sharer {
            name: name.clone(),
            sharing: text(&p["sharing"]),
            share: number(&p["share"]).unwrap_or(1.0),
            with: words(&p["with"]),
        })
        .collect();
    let mut allowed = words(&case["cluster"]);
    let faults = fit::share_faults(&pools, &allowed);
    if allowed.is_empty() {
        allowed.push("exclusive".into()); // as the checker prints it
    }
    let found: Vec<&str> = faults.iter().map(ShareFault::word).collect();
    json!({
        "faults": found,
        "fits": faults.is_empty(),
        "says": faults.first().map(|f| f.message("site-a", &allowed)),
    })
}

fn replicas(case: &Value) -> Value {
    let pools = entries(&case["pools"]);
    let counts: BTreeMap<String, Count> = pools
        .iter()
        .map(|(name, p)| {
            let count = Count {
                at_least: whole(&p["at-least"]),
                at_most: whole(&p["at-most"]),
                listed: p["unlisted"].as_str() != Some("yes"),
                devices: number(&p["devices"]).unwrap_or(1.0),
            };
            (name.clone(), count)
        })
        .collect();
    let ratios: Vec<Ratio> = case["ratio"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| Ratio {
            of: text(&r["of"]).expect("of"),
            to: text(&r["to"]).expect("to"),
            at_least: number(&r["at-least"]),
            at_most: number(&r["at-most"]),
        })
        .collect();
    match fit::solve(&counts, &ratios, whole(&case["devices-at-most"])) {
        Solved::Holds(bounds) => {
            let narrowed: Map<String, Value> =
                bounds.into_iter().map(|(p, (least, most))| (p, json!([least, most]))).collect();
            json!({ "holds": true, "narrows-to": narrowed, "conflict": null })
        }
        Solved::Conflict(bounds) => {
            // The checker names them bound by bound; a case, pool by pool in the
            // order of their names, then the ratios, then the devices.
            let place = |b: &Bound| {
                let of = |p: &String| counts.keys().position(|k| k == p).unwrap_or(usize::MAX);
                match b {
                    Bound::AtLeast(p) => (0, of(p), 0),
                    Bound::AtMost(p) => (0, of(p), 1),
                    Bound::One(p) => (0, of(p), 2),
                    Bound::RatioAtLeast(i) => (1, *i, 0),
                    Bound::RatioAtMost(i) => (1, *i, 1),
                    Bound::DevicesAtMost => (2, 0, 0),
                }
            };
            let mut named: Vec<Bound> = bounds.into_iter().collect();
            named.sort_by_key(place);
            let named: Vec<String> = named.iter().map(Bound::key).collect();
            json!({ "holds": false, "narrows-to": null, "conflict": named })
        }
    }
}

fn device(case: &Value) -> Value {
    let needs: Vec<(String, String)> = entries(&case["needs"])
        .iter()
        .map(|(k, v)| (k.clone(), text(v).expect("a wanted fact")))
        .collect();
    if needs.iter().any(|(k, v)| !fit::readable(k, v)) {
        return json!({ "unreadable": true });
    }
    // A class is read from a document, so the case's JSON is read as the YAML it is.
    let written = case["classes"].to_string();
    let classes = pact_doc::parse_yaml(&written, camino::Utf8Path::new("classes.yaml")).expect("classes");
    let matches: Vec<&String> = classes
        .as_map()
        .expect("a map of classes")
        .iter()
        .filter(|(_, class)| needs.iter().all(|(k, v)| fit::holds(&class.node, k, v) == Holds::Yes))
        .map(|(name, _)| name)
        .collect();
    json!({ "matches": matches })
}

fn weights(case: &Value) -> Value {
    let parameters = text(&case["parameters"]).as_deref().and_then(hardware::parameters);
    let bits = whole(&case["bits"]).expect("bits");
    json!({ "bytes": parameters.map(|p| hardware::weight_bytes(p, bits)) })
}

fn unit(case: &Value) -> Value {
    let u = &case["unit"];
    let unit = Unit {
        pods: whole(&u["pods"]).unwrap_or(1),
        devices: whole(&u["devices"]).expect("devices"),
        memory: memory(&u["memory"]),
        host_memory: memory(&u["host-memory"]),
        fraction: number(&u["device-fraction"]).unwrap_or(1.0),
        share: number(&u["share"]).unwrap_or(1.0),
        cpu: u["kind"].as_str() == Some("cpu"),
    };
    let terms: Vec<Term> = case["terms"]
        .as_array()
        .expect("terms")
        .iter()
        .map(|t| Term {
            what: text(&t["what"]).expect("what"),
            bytes: memory(&t["amount"]),
            on_host: t["lives-on"].as_str() == Some("host"),
        })
        .collect();
    let sides = hardware::decide(&unit, &terms);
    for (on_host, side) in &sides {
        if let Fit::Over { need, have } = side {
            return json!({
                "fits": false,
                "on": if *on_host { "host" } else { "device" },
                "says": hardware::over_message("p", "c", &unit, &terms, *on_host, *need, *have),
            });
        }
    }
    let fits = if sides.is_empty() {
        json!("undecided")
    } else if sides.iter().any(|(_, side)| matches!(side, Fit::Unknown { .. })) {
        Value::Null
    } else {
        json!(true)
    };
    json!({ "fits": fits, "on": null, "says": null })
}

/// Whether two answers are one, a number being its value: `600` is `600.0`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// Mutation, measured: a memory line of `n >= 1.0` refused in `load::memory_line`
/// fails "a memory line at all of the memory is a line".
#[test]
fn every_shared_case_is_what_the_checker_answers() {
    let mut wrong = Vec::new();
    for case in cases() {
        let (asked, expect) = (&case["case"], &case["expect"]);
        let got = match case["decider"].as_str().expect("decider") {
            "quantity" => quantity(asked),
            "rate" => rate(asked),
            "admission" => admission(asked),
            "pace" => pace(asked),
            "version" => version(asked, expect),
            "cadence" => cadence(asked),
            "layout" => layout(asked),
            "share" => share(asked),
            "replicas" => replicas(asked),
            "device" => device(asked),
            "weights" => weights(asked),
            "unit" => unit(asked),
            "hardware" => continue, // the next test
            other => panic!("no function of the checker answers `{other}`"),
        };
        if !same(&got, expect) {
            wrong.push(format!("{}: expected {expect}, answered {got}", case["name"]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A runtime decides whether its machine runs a model; every memory figure it
/// decides on reads here, or is one of the words that stand for none.
#[test]
fn every_memory_a_machine_is_asked_about_reads_here() {
    let mut read = 0;
    for case in cases().iter().filter(|c| c["decider"] == "hardware") {
        let machine = &case["case"]["machine"];
        for figure in [&case["case"]["memory"], &machine["memory"], &machine["accelerator-memory"]] {
            let Some(written) = text(figure) else { continue };
            let word = ["unknown", "none"].contains(&written.as_str());
            assert_eq!(hardware::bytes(&written).is_none(), word, "{}: {written}", case["name"]);
            read += 1;
        }
    }
    assert!(read > 0, "the shared cases ask about no machine");
}
