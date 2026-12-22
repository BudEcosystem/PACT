//! The published rows as a patch for the host's `catalog.yaml`, and the
//! cost to serve as a report beside it (`pact publish` without `--json`).
//!
//! Every string is written double-quoted, so the patch reads back as the
//! same values whatever they hold; keys are written bare when they are
//! plain words.

use serde_json::Value;

use super::PublishedRow;

/// `rows` as `models:` entries of a catalogue, under a comment saying what
/// they are.
pub fn row_patch_yaml(deployment: &str, rows: &[PublishedRow]) -> String {
    let mut out = format!(
        "# What deployment '{deployment}' publishes (docs/101 §5.2): a patch for the host's\n\
         # catalog.yaml, never written into a tree. Every figure names the measurement it\n\
         # came from; a figure left out is unknown.\nmodels:\n"
    );
    for row in rows {
        let mut entry = serde_json::Map::new();
        entry.insert("served-by".into(), Value::Array(vec![row.served_by.clone()]));
        for (key, value) in [("capabilities", &row.capabilities), ("speed", &row.speed), ("cost", &row.cost)] {
            let empty = value.is_null() || value.as_object().is_some_and(serde_json::Map::is_empty);
            if !empty {
                entry.insert(key.into(), as_written(value));
            }
        }
        out.push_str(&format!("  {}:\n", key(&row.model)));
        out.push_str(&yaml(&Value::Object(entry), 4));
        if !row.unknown.is_empty() {
            out.push_str(&format!("    # unknown: {}\n", row.unknown.join(", ")));
        }
        for (figure, why) in &row.unknown_because {
            out.push_str(&format!("    # {figure} is unknown: {}\n", one_line(why)));
        }
    }
    out
}

/// A figure as a catalogue row writes it: the statistic a measurement holds
/// at is the row's `speed.statistic` (one fact, one place), never a key of
/// a figure's `provenance:`, which the schema's `provenance` group does not
/// have — so it is taken off every provenance here, and the patch reads as
/// a row (phase 6, D12). `--json` keeps it on each figure.
fn as_written(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| {
                    let x = match (k.as_str(), x) {
                        ("provenance", Value::Object(p)) => {
                            Value::Object(p.iter().filter(|(pk, _)| pk.as_str() != "statistic").map(|(pk, pv)| (pk.clone(), pv.clone())).collect())
                        }
                        _ => as_written(x),
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(as_written).collect()),
        other => other.clone(),
    }
}

/// Text on one line, for a comment.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The cost to serve of the first row that has one, as lines of text; when
/// none has one, why.
pub fn cost_report_text(rows: &[PublishedRow]) -> String {
    let Some(report) = rows.iter().find_map(|r| r.cost_to_serve.as_ref()) else {
        let why = rows
            .iter()
            .find_map(|r| r.unknown_because.get("cost-to-serve"))
            .map_or_else(|| "a device's price, or the measured throughput, is not known".to_string(), |w| one_line(w));
        return format!("cost to serve: unknown ({why})\n");
    };
    let mut out = String::from("# cost to serve — a report, never the price callers are charged\ncost-to-serve:\n");
    out.push_str(&yaml(report, 2));
    out
}

fn key(k: &str) -> String {
    let plain = !k.is_empty()
        && k.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
    if plain { k.to_string() } else { scalar(&Value::String(k.to_string())) }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Object(m) if m.is_empty() => "{}".to_string(),
        Value::Array(a) if a.is_empty() => "[]".to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn nested(v: &Value) -> bool {
    match v {
        Value::Object(m) => !m.is_empty(),
        Value::Array(a) => !a.is_empty(),
        _ => false,
    }
}

/// `v` as block YAML, every line indented by `indent` spaces.
pub fn yaml(v: &Value, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let mut out = String::new();
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, x) in m {
                if nested(x) {
                    out.push_str(&format!("{pad}{}:\n{}", key(k), yaml(x, indent + 2)));
                } else {
                    out.push_str(&format!("{pad}{}: {}\n", key(k), scalar(x)));
                }
            }
        }
        Value::Array(a) if !a.is_empty() => {
            for x in a {
                if nested(x) {
                    let inner = yaml(x, indent + 2);
                    // The first line of the item goes after the dash.
                    let rest = inner.strip_prefix(&" ".repeat(indent + 2)).unwrap_or(&inner);
                    out.push_str(&format!("{pad}- {rest}"));
                } else {
                    out.push_str(&format!("{pad}- {}\n", scalar(x)));
                }
            }
        }
        other => out.push_str(&format!("{pad}{}\n", scalar(other))),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Mutation, measured: writing strings bare fails the round trip (a
    /// date and a figure read back as other values); dropping the `- `
    /// before a list item fails it too.
    #[test]
    fn the_patch_reads_back_as_the_same_values() {
        let v = json!({"served-by": [{"runtime": "e", "serves": ["chat"]}], "date": "2026-12-01", "value": "32768", "n": 3, "x": {}});
        let text = yaml(&v, 0);
        let back = pact_doc::parse_yaml(&text, camino::Utf8Path::new("p.yaml")).unwrap();
        assert_eq!(back.to_json(), v, "{text}");
    }
}
