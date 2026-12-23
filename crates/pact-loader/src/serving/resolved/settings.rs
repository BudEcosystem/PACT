//! A pool's settings, from the neutral names it writes to the engine's own
//! spelling (docs/102 §4.5, the `settings` section; §17.3).
//!
//! A pool writes a setting by its neutral name (`memory.device-fraction`) and
//! a neutral value. The engine record's `settings.<neutral>` token, resolved
//! under the pool's capability key (plugins included), says how it reaches
//! the engine:
//!
//! | Token field | Becomes |
//! |---|---|
//! | `name` | the engine's own name: a flag, a variable or a key |
//! | `into` | `flag` (when it says none), `env`, `file` or `json-path-in` |
//! | `in` | the file, or the flag that takes a document, it is written inside |
//! | `path` | where inside that file or document, as dotted keys |
//! | `format` | how that file is written: `yaml`, `json`, `toml` or `properties` |
//! | `writes` | the arguments the value is written as, for a setting whose values are not written after its name (`yes: [--enable-x]`) |
//! | `also-writes` | arguments added beside it |
//! | `written-as` | the engine's word for the neutral value (`static: fixed`) |
//! | `unit` | the unit the engine reads it in: an amount of memory or a length of time is written in that unit |
//! | `lossy`, `lossy-values` | whether the value may change an answer ([`lossy`]) |
//!
//! `bound_at` is filled by the builder from the fields table.
//!
//! **Assembly** is generic: several settings `json-path-in` one flag become
//! one JSON document, its keys placed in the order of their paths
//! ([`documents`]); settings `into: file` become the entries of that file,
//! by path ([`files`]). Nothing here knows what any flag means.

use std::collections::BTreeMap;

use pact_doc::Node;

use super::SettingNode;
use super::ids;
use crate::serving::capability;
use crate::serving::{Catalogue, Merged, at, text_of, words};

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

/// The setting token of `neutral` for pool `pool`, under the pool's key.
fn token<'a>(cat: &Catalogue<'a>, merged: &Merged, pool: &str, neutral: &str) -> Option<&'a Node> {
    let key = super::tokens::capability_key(cat, merged, pool)?;
    capability::found_under(cat, &key, "settings", neutral).map(|f| f.token.node)
}

/// Whether the value pool `pool` writes for `neutral` may change an answer:
/// the token says `lossy: yes`, or lists the value under `lossy-values`.
pub fn lossy(cat: &Catalogue, merged: &Merged, pool: &str, neutral: &str) -> bool {
    let Some(t) = token(cat, merged, pool, neutral) else {
        return false;
    };
    if text(t, "lossy").as_deref() == Some("yes") {
        return true;
    }
    let value = at(&merged.node, &format!("pools.{pool}.settings.{neutral}")).and_then(text_of);
    value.is_some_and(|v| words(t.get("lossy-values")).contains(&v))
}

/// How many bytes one of `unit` is, for a unit of memory.
fn bytes_in(unit: &str) -> Option<f64> {
    Some(match unit {
        "bytes" | "B" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        "KiB" => 1024.0,
        "MiB" => 1024f64.powi(2),
        "GiB" => 1024f64.powi(3),
        "TiB" => 1024f64.powi(4),
        _ => return None,
    })
}

/// How many seconds one of `unit` is, for a unit of time.
fn seconds_in(unit: &str) -> Option<f64> {
    Some(match unit {
        "ms" | "milliseconds" => 1e-3,
        "s" | "seconds" => 1.0,
        "m" | "minutes" => 60.0,
        "h" | "hours" => 3600.0,
        _ => return None,
    })
}

/// A length of time written as a number and one unit — `500ms`, `2 s` —
/// in seconds.
fn seconds(text: &str) -> Option<f64> {
    let text = text.trim();
    let at = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = text.split_at(at);
    Some(number.trim().parse::<f64>().ok()? * seconds_in(unit.trim())?)
}

/// A number as an engine reads it: whole when it is whole.
fn shown(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

/// `value` in the engine's `unit`, where it reads as an amount of that kind;
/// as written otherwise.
pub fn in_unit(value: &str, unit: &str) -> String {
    if let (Some(scale), Some(amount)) = (bytes_in(unit), crate::hardware::bytes(value)) {
        return shown(amount as f64 / scale);
    }
    if let (Some(scale), Some(s)) = (seconds_in(unit), seconds(value)) {
        return shown(s / scale);
    }
    value.to_string()
}

/// The settings pool `pool` writes, one node each, sorted by id, each in the
/// engine's own spelling where its record gives one.
pub fn settings(cat: &Catalogue, merged: &Merged, pool: &str) -> Vec<SettingNode> {
    let Some(map) = at(&merged.node, &format!("pools.{pool}.settings")).and_then(Node::as_map) else {
        return Vec::new();
    };
    let mut out: Vec<SettingNode> = map
        .iter()
        .map(|(neutral, entry)| {
            let value = text_of(&entry.node).unwrap_or_default();
            let t = token(cat, merged, pool, neutral);
            let unit = t.and_then(|t| text(t, "unit"));
            let spelled = t.map(|t| {
                let word = t
                    .get("written-as")
                    .and_then(|w| w.get(&value))
                    .and_then(text_of)
                    .unwrap_or_else(|| value.clone());
                match &unit {
                    Some(u) => in_unit(&word, u),
                    None => word,
                }
            });
            SettingNode {
                id: ids::setting(&merged.name, pool, neutral),
                neutral: neutral.clone(),
                name: t.and_then(|t| text(t, "name")),
                into: t.map(|t| text(t, "into").unwrap_or_else(|| "flag".to_string())),
                inside: t.and_then(|t| text(t, "in")),
                path: t.and_then(|t| text(t, "path")),
                format: t
                    .filter(|t| text(t, "into").as_deref() == Some("file"))
                    .map(|t| text(t, "format").unwrap_or_else(|| "yaml".to_string())),
                writes: t.and_then(|t| t.get("writes")?.get(&value)).map(|n| words(Some(n))),
                also_writes: t.map(|t| words(t.get("also-writes"))).unwrap_or_default(),
                unit,
                spelled,
                lossy: lossy(cat, merged, pool, neutral),
                value,
                bound_at: "start".to_string(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// A value as JSON: a whole number, a number or `true`/`false` when it reads
/// as one, else text.
pub fn json_value(text: &str) -> serde_json::Value {
    if let Ok(i) = text.parse::<i64>() {
        return serde_json::Value::from(i);
    }
    if let Ok(f) = text.parse::<f64>()
        && f.is_finite()
        && let Some(n) = serde_json::Number::from_f64(f)
    {
        return serde_json::Value::Number(n);
    }
    match text {
        "true" => serde_json::Value::Bool(true),
        "false" => serde_json::Value::Bool(false),
        _ => serde_json::Value::String(text.to_string()),
    }
}

/// Put `value` at the dotted `path` of `doc`, making the objects on the way.
fn put(doc: &mut serde_json::Value, path: &[&str], value: serde_json::Value) {
    let Some((first, rest)) = path.split_first() else {
        *doc = value;
        return;
    };
    if !doc.is_object() {
        *doc = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(map) = doc.as_object_mut() {
        let slot = map.entry((*first).to_string()).or_insert(serde_json::Value::Null);
        put(slot, rest, value);
    }
}

/// The JSON documents the settings written `json-path-in` a flag make: one
/// per flag (`in:`, else the setting's own name), sorted by flag, each with
/// its keys placed in the order of their paths (`/a/b` before `/a/c` before
/// `/b`), whatever order the pool wrote them in. A value that reads as a
/// number or `true`/`false` is one.
pub fn documents(settings: &[SettingNode]) -> Vec<(String, serde_json::Value)> {
    let mut by_flag: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for s in settings.iter().filter(|s| s.into.as_deref() == Some("json-path-in")) {
        let Some(flag) = s.inside.clone().or_else(|| s.name.clone()) else {
            continue;
        };
        let path = s.path.clone().or_else(|| s.name.clone()).unwrap_or_else(|| s.neutral.clone());
        let pointer = format!("/{}", path.split('.').filter(|k| !k.is_empty()).collect::<Vec<_>>().join("/"));
        let value = s.spelled.clone().unwrap_or_else(|| s.value.clone());
        by_flag.entry(flag).or_default().push((pointer, value));
    }
    by_flag
        .into_iter()
        .map(|(flag, mut leaves)| {
            leaves.sort();
            let mut doc = serde_json::Value::Object(serde_json::Map::new());
            for (pointer, value) in leaves {
                let keys: Vec<&str> = pointer.split('/').filter(|k| !k.is_empty()).collect();
                put(&mut doc, &keys, json_value(&value));
            }
            (flag, doc)
        })
        .collect()
}

/// The entries of the files the settings written `into: file` make: one per
/// file (`in:`, else the setting's own name), sorted by file, each with its
/// `(path, value)` entries sorted by path.
pub fn files(settings: &[SettingNode]) -> Vec<(String, Vec<(String, String)>)> {
    let mut by_file: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for s in settings.iter().filter(|s| s.into.as_deref() == Some("file")) {
        let Some(file) = s.inside.clone().or_else(|| s.name.clone()) else {
            continue;
        };
        let path = s.path.clone().or_else(|| s.name.clone()).unwrap_or_else(|| s.neutral.clone());
        let value = s.spelled.clone().unwrap_or_else(|| s.value.clone());
        by_file.entry(file).or_default().push((path, value));
    }
    by_file
        .into_iter()
        .map(|(f, mut e)| {
            e.sort();
            (f, e)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(neutral: &str, into: &str, inside: Option<&str>, path: &str, value: &str) -> SettingNode {
        SettingNode {
            neutral: neutral.into(),
            value: value.into(),
            name: Some(format!("--{neutral}")),
            into: Some(into.into()),
            inside: inside.map(str::to_string),
            path: Some(path.into()),
            spelled: Some(value.into()),
            ..SettingNode::default()
        }
    }

    #[test]
    fn settings_in_one_flag_are_one_document_keyed_by_path() {
        let s = vec![
            setting("b", "json-path-in", Some("--config"), "cache.size", "64"),
            setting("a", "json-path-in", Some("--config"), "cache.kind", "paged"),
            setting("c", "json-path-in", Some("--config"), "batch", "0.5"),
            setting("d", "json-path-in", Some("--other"), "on", "true"),
            setting("e", "flag", None, "", "1"),
        ];
        let docs = documents(&s);
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].0, "--config");
        assert_eq!(
            super::super::json::canonical(&docs[0].1),
            r#"{"batch":0.5,"cache":{"kind":"paged","size":64}}"#
        );
        let keys: Vec<&String> = docs[0].1.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["batch", "cache"], "placed in the order of their paths");
        assert_eq!(docs[1].1["on"], serde_json::Value::Bool(true));
    }

    #[test]
    fn a_value_is_written_in_the_engines_unit() {
        assert_eq!(in_unit("2 GB", "bytes"), "2000000000");
        assert_eq!(in_unit("1 GiB", "MiB"), "1024");
        assert_eq!(in_unit("500ms", "s"), "0.5");
        assert_eq!(in_unit("2s", "ms"), "2000");
        assert_eq!(in_unit("lots", "bytes"), "lots", "what does not read is written as it is");
        assert_eq!(in_unit("0.9", "GB"), "0.9");
    }

    #[test]
    fn settings_into_a_file_are_its_entries_by_path() {
        let s = vec![
            setting("b", "file", Some("engine.conf"), "z.size", "1"),
            setting("a", "file", Some("engine.conf"), "a.kind", "x"),
        ];
        assert_eq!(
            files(&s),
            vec![("engine.conf".to_string(), vec![("a.kind".into(), "x".into()), ("z.size".into(), "1".into())])]
        );
    }
}
