//! **Choice nodes** (docs/102 §7.3 "Alternatives", §7.6 `decided`; plan §4.1).
//! Owner: slice S1.
//!
//! One [`Choice`] per `decided.<path>` that writes `instead-of`: an or-node at
//! the node that holds `<path>` ([`super::lower::Lower::holders`]), its id the
//! resolved deployment's decision id (`<d>#decision/<path>`). Its
//! alternatives are the value chosen (index 0, `chosen: 0` — the `decided:`
//! entry is its one writer) and then each value set aside, in the order
//! written. An alternative is **legal** when it names something that exists
//! and checks:
//!
//! - a package pin (a list of groups whose field `names: packages` beside a
//!   `version`, as `uses` is), written `<package>@<version>` — several
//!   joined by `, ` — when each version exists and is not research
//!   ([`pact_loader::serving::research::never_bound`] on its `status:`);
//! - a field that `names:` something, when the thing exists;
//! - any other field, when the value is one of the field's type (a whole
//!   number, a number, a length of time, one of its words, yes or no).
//!
//! An alternative that is not legal says why; a legal one set aside says the
//! `because:` it lost for. A choice none of whose alternatives is legal is
//! refused by the structural invariants
//! ([`crate::invariants::structure::choices`]):
//! `ir/a-choice-with-no-legal-alternative`.

use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::ids;
use pact_schema::{Field, Group, Schema, Ty};
use serde_json::Value;

use super::Inputs;
use super::lower::Lower;
use crate::ir::{Alternative, Choice, Ir, Level};

pub(crate) fn build(inputs: &Inputs, ir: &mut Ir) {
    let rd = inputs.deployment;
    let cat = &inputs.catalogue;
    let low = Lower::new(rd, ir);
    let mut out = Vec::new();
    for f in &rd.fields {
        let Some(list) = f.decided.as_ref().and_then(|d| d.get("instead-of")).and_then(Value::as_array) else {
            continue;
        };
        let (held, _) = low.holders(&f.path);
        let at = held.first().cloned().unwrap_or_else(|| ids::route(&rd.deployment));
        let level = ir
            .node(&at)
            .map(|n| n.level)
            .or_else(|| ir.hyperedge(&at).and_then(|h| h.level))
            .unwrap_or(Level::L3);
        let at_path = field_at(cat.schema, &f.path);
        let mut alternatives = Vec::new();
        let chosen = written(at_path.map(|(_, t)| t), &f.value);
        let (legal, why) = legality(cat, at_path, &chosen);
        alternatives.push(Alternative { index: 0, value: chosen, lowering: None, legal, why });
        for alt in list {
            let Some(value) = alt.get("value").map(text) else {
                continue;
            };
            let because = alt.get("because").map(text);
            let (legal, why) = legality(cat, at_path, &value);
            let why = if legal { because } else { why };
            alternatives.push(Alternative { index: alternatives.len(), value, lowering: None, legal, why });
        }
        out.push(Choice {
            id: ids::decision(&rd.deployment, &f.path),
            level,
            at,
            decided: Some(format!("decided.{}", f.path)),
            alternatives,
            chosen: Some(0),
        });
    }
    ir.choices.extend(out);
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    }
}

/// Where a fields-table path lands in the `deployment` group: the field
/// that holds it, and the type of the value at the path — the field's own,
/// or, for an entry of a map of plain values (`unit.parallel.tp`), the
/// map's value type. Map keys and keyed list items are stepped over as the
/// fields table writes them.
pub(crate) fn field_at<'s>(schema: &'s Schema, path: &str) -> Option<(&'s Field, &'s Ty)> {
    let segs: Vec<&str> = path.split('.').collect();
    in_group(schema, schema.group("deployment")?, &segs)
}

fn in_group<'s>(schema: &'s Schema, g: &'s Group, segs: &[&str]) -> Option<(&'s Field, &'s Ty)> {
    let (first, rest) = segs.split_first()?;
    let f = g.fields.iter().find(|f| f.name == *first)?;
    if rest.is_empty() {
        return Some((f, &f.ty));
    }
    in_ty(schema, f, &f.ty, !f.keyed_by.is_empty(), rest)
}

fn in_ty<'s>(schema: &'s Schema, f: &'s Field, ty: &'s Ty, keyed: bool, segs: &[&str]) -> Option<(&'s Field, &'s Ty)> {
    match ty {
        Ty::Group(name) => in_group(schema, schema.group(name)?, segs),
        Ty::MapOf(inner) => match inner.as_ref() {
            Ty::Group(_) | Ty::MapOf(_) | Ty::ListOf(_) => (1..segs.len()).find_map(|k| in_ty(schema, f, inner, false, &segs[k..])),
            plain => Some((f, plain)),
        },
        Ty::ListOf(inner) if keyed => (1..segs.len()).find_map(|k| in_ty(schema, f, inner, false, &segs[k..])),
        _ => None,
    }
}

/// Whether a value's type is a list of package pins.
fn pins(ty: Option<&Ty>, pin_group: impl Fn(&str) -> bool) -> bool {
    matches!(ty, Some(Ty::ListOf(inner)) if matches!(inner.as_ref(), Ty::Group(g) if pin_group(g)))
}

/// The value chosen, as an alternative is written: a list of package pins as
/// `<package>@<version>`, joined by `, `; anything else as its text.
fn written(ty: Option<&Ty>, value: &Value) -> String {
    if let (Some(Ty::ListOf(_)), Value::Array(items)) = (ty, value) {
        let pinned: Vec<String> = items
            .iter()
            .filter_map(|i| Some(format!("{}@{}", text(i.get("package")?), text(i.get("version")?))))
            .collect();
        if pinned.len() == items.len() && !pinned.is_empty() {
            return pinned.join(", ");
        }
    }
    text(value)
}

/// Whether `value` is legal where `at` (the field, and the type of the
/// value there) says, and why not when it is not.
fn legality(cat: &Catalogue, at: Option<(&Field, &Ty)>, value: &str) -> (bool, Option<String>) {
    let value = value.trim();
    if value.is_empty() {
        return (false, Some("it names nothing".into()));
    }
    let is_pin_group = |g: &str| {
        cat.schema
            .group(g)
            .is_some_and(|g| g.fields.iter().any(|f| f.names.iter().any(|n| n == "packages")) && g.fields.iter().any(|f| f.name == "version"))
    };
    if pins(at.map(|(_, t)| t), is_pin_group) {
        for pin in value.split(',').map(str::trim) {
            let Some((name, version)) = pin.rsplit_once('@') else {
                return (false, Some(format!("'{pin}' is no `<package>@<version>`")));
            };
            let Some(package) = cat.packages(name, version) else {
                return (false, Some(format!("the catalogue has no package '{name}' at version {version}")));
            };
            let status = package.get("status").and_then(pact_loader::serving::text_of).unwrap_or_default();
            if pact_loader::serving::research::never_bound(&status) {
                return (false, Some(format!("'{name}@{version}' is research, and is never bound")));
            }
        }
        return (true, None);
    }
    let Some((field, ty)) = at else {
        return (true, None);
    };
    let names: &[String] = if std::ptr::eq(ty, &field.ty) { &field.names } else { &[] };
    for map in names {
        let found = match map.strip_prefix('^') {
            Some(_) => true,
            None => cat.root.get(map).and_then(|m| m.get(value)).is_some() || cat.subject(map).is_some_and(|m| m.get(value).is_some()),
        };
        if !found {
            return (false, Some(format!("the catalogue has no '{value}' under {map}")));
        }
    }
    let ok = match ty {
        Ty::Integer => value.parse::<i64>().is_ok(),
        Ty::Number => value.parse::<f64>().is_ok(),
        Ty::Duration => pact_control::duration(value).is_some(),
        Ty::YesNo => matches!(value, "yes" | "no" | "true" | "false" | "on" | "off"),
        Ty::OneOf(words) => words.iter().any(|w| w == value),
        _ => true,
    };
    if ok { (true, None) } else { (false, Some(format!("'{value}' is not {}", ty.describe()))) }
}
