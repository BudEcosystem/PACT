//! A demand as `pact demand --json` prints it, read back for `pact plan
//! --demand` (S5).
//!
//! The document is `{workspace, digest, runs, volume, against, demands: [...],
//! into}`; each demand is [`pact_control::demand::Demand::to_json`] with the
//! report's own keys beside it (`unknown`, `gap-mean-seconds`, `runs`, and
//! with `--against` the comparisons). One demand alone (`Demand::to_json`)
//! reads too. Every field of a demand is read as `to_json` writes it; the
//! report's extra keys are passed over, since they are said about the demand
//! and are not part of it. A volume is never read: how often requests arrive
//! is the host's to say, and a demand that carries an arrival rate is
//! refused rather than taken at its word.

use std::collections::BTreeMap;

use pact_control::demand::{Demand, RequestShape, Spread, Totals, Turns};
use pact_diag::{Diagnostic, Span};
use serde_json::Value;

/// The rule a demand file that does not read is refused under.
pub const A_DEMAND_THAT_DOES_NOT_READ: &str = "cli/a-demand-that-does-not-read";

/// The keys a demand of `pact demand --json` writes, and the report's own.
const DEMAND_KEYS: &[&str] = &[
    "workspace",
    "agent",
    "model",
    "promises",
    "implied",
    "requests",
    "turns",
    "reuse",
    "rounds",
    "requirements",
    "residency",
    "totals",
    "volume",
    "refusals",
    // The report's, said about the demand.
    "unknown",
    "gap-mean-seconds",
    "runs",
    "cache",
    "rounds-not-counted",
    "requirements-against",
    "bind",
];

/// Every demand of `text` (the JSON of `pact demand --json`, or one demand
/// alone), in the order written. `file` names it in what is refused.
pub fn read_demands(text: &str, file: &str) -> Result<Vec<Demand>, Vec<Diagnostic>> {
    let refuse = |why: String| {
        vec![Diagnostic::error(
            A_DEMAND_THAT_DOES_NOT_READ,
            Span::whole_file(file),
            format!("The demand '{file}' does not read: {why}."),
            "Give `--demand` what `pact demand <workspace> --traces <trace> --json` prints.".to_string(),
        )]
    };
    let doc: Value = serde_json::from_str(text).map_err(|e| refuse(format!("it is not JSON ({e})")))?;
    let items: Vec<&Value> = match doc.get("demands") {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(_) => return Err(refuse("`demands` is not a list".to_string())),
        None if doc.get("model").is_some() => vec![&doc],
        None => return Err(refuse("it has no `demands:` list and is not one demand".to_string())),
    };
    let mut out = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        out.push(one(item).map_err(|why| refuse(format!("demand {}: {why}", i + 1)))?);
    }
    Ok(out)
}

fn one(v: &Value) -> Result<Demand, String> {
    let Value::Object(map) = v else {
        return Err("it is not a set of fields".to_string());
    };
    if let Some(k) = map.keys().find(|k| !DEMAND_KEYS.contains(&k.as_str())) {
        return Err(format!("`{k}` is not something a demand says"));
    }
    if let Some(volume) = map.get("volume").and_then(Value::as_str)
        && volume.trim() != "the host's"
    {
        return Err(format!(
            "its volume is `{volume}`, and how often requests arrive is the host's to say, never a demand's"
        ));
    }
    let text = |k: &str| map.get(k).and_then(Value::as_str).map(|s| s.trim().to_string());
    let model = text("model").filter(|m| !m.is_empty()).ok_or("it names no model")?;
    let strings = |k: &str| -> Result<BTreeMap<String, String>, String> {
        match map.get(k) {
            None | Some(Value::Null) => Ok(BTreeMap::new()),
            Some(Value::Object(m)) => m
                .iter()
                .map(|(k2, v)| match v {
                    Value::String(s) => Ok((k2.clone(), s.trim().to_string())),
                    Value::Number(n) => Ok((k2.clone(), n.to_string())),
                    _ => Err(format!("`{k}.{k2}` is not a value")),
                })
                .collect(),
            Some(_) => Err(format!("`{k}` is not a set of values")),
        }
    };
    let requests = match map.get("requests") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.iter().map(shape).collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err("`requests` is not a list".to_string()),
    };
    let turns = match map.get("turns") {
        None | Some(Value::Null) => None,
        Some(t) => Some(Turns {
            per_session: spread(t.get("per-session"), "turns.per-session")?.unwrap_or_default(),
            gap_seconds: spread(t.get("gap-seconds"), "turns.gap-seconds")?.unwrap_or_default(),
        }),
    };
    let mut rounds = BTreeMap::new();
    if let Some(Value::Object(m)) = map.get("rounds") {
        for (k, s) in m {
            if let Some(s) = spread(Some(s), &format!("rounds.{k}"))? {
                rounds.insert(k.clone(), s);
            }
        }
    }
    let count = |k: &str| map.get("totals").and_then(|t| t.get(k)).and_then(Value::as_u64).unwrap_or(0);
    let mut implied: Vec<String> = match map.get("implied") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    };
    implied.sort();
    Ok(Demand {
        workspace: text("workspace").unwrap_or_default(),
        agent: text("agent"),
        model,
        promises: strings("promises")?,
        implied,
        requests,
        turns,
        reuse: spread(map.get("reuse"), "reuse")?,
        rounds,
        requirements: strings("requirements")?,
        residency: text("residency"),
        totals: Totals {
            input_without_reuse: count("input-without-reuse"),
            input_with_reuse: count("input-with-reuse"),
        },
        volume: "the host's".to_string(),
        refusals: Vec::new(),
    })
}

fn shape(v: &Value) -> Result<RequestShape, String> {
    Ok(RequestShape {
        share: v.get("share").and_then(Value::as_f64).ok_or("a request shape has no `share`")?,
        input: spread(v.get("in"), "in")?.ok_or("a request shape has no `in`")?,
        output: spread(v.get("out"), "out")?.ok_or("a request shape has no `out`")?,
        images: spread(v.get("images"), "images")?,
        audio_seconds: spread(v.get("audio-seconds"), "audio-seconds")?,
    })
}

fn spread(v: Option<&Value>, at: &str) -> Result<Option<Spread>, String> {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let f = |k: &str| {
        v.get(k)
            .and_then(Value::as_f64)
            .filter(|x| x.is_finite() && *x >= 0.0)
            .ok_or(format!("`{at}.{k}` is not a figure at or above nothing"))
    };
    Ok(Some(Spread {
        at_least: f("at-least")?,
        typical: f("typical")?,
        p95: f("p95")?,
        at_most: f("at-most")?,
        samples: v.get("samples").and_then(Value::as_u64).ok_or(format!("`{at}.samples` is not a count"))?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `Demand::to_json` writes reads back as the same demand.
    ///
    /// Mutation, measured: reading `p95` from `typical` fails the equality.
    #[test]
    fn a_demand_reads_back_as_it_was_written() {
        let s = Spread { at_least: 1.0, typical: 2.0, p95: 3.0, at_most: 4.0, samples: 5 };
        let d = Demand {
            workspace: "w".into(),
            agent: Some("a".into()),
            model: "m".into(),
            promises: [("first-reply-within".to_string(), "1s".to_string())].into(),
            implied: vec!["first-reply-within".into()],
            requests: vec![RequestShape { share: 1.0, input: s, output: s, images: None, audio_seconds: None }],
            turns: Some(Turns { per_session: s, gap_seconds: s }),
            reuse: Some(s),
            rounds: BTreeMap::new(),
            requirements: BTreeMap::new(),
            residency: None,
            totals: Totals { input_without_reuse: 7, input_with_reuse: 6 },
            volume: "the host's".into(),
            refusals: Vec::new(),
        };
        let text = serde_json::json!({"demands": [d.to_json()]}).to_string();
        assert_eq!(read_demands(&text, "d.json").unwrap(), vec![d]);
    }

    /// Mutation, measured: dropping the volume check lets the rate through.
    #[test]
    fn a_demand_that_carries_a_volume_is_refused() {
        let text = r#"{"model": "m", "volume": "5 per second"}"#;
        let refused = read_demands(text, "d.json").unwrap_err();
        assert_eq!(refused[0].rule, A_DEMAND_THAT_DOES_NOT_READ);
        assert!(refused[0].message.contains("host's"), "{}", refused[0].message);
    }
}
