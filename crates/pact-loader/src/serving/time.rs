//! **Bind time and decisions** of the serving extension
//! (docs/101 §4.10, docs/102 §4.4).
//!
//! A deployment's `decided:` says how each value was chosen, keyed by where
//! the value is written — `pools.readers.unit.parallel.tp`. It is also the one
//! place a deployment may say how late a value may change
//! (`decided.<path>.bound-at`), and it may only narrow what the schema and the
//! engine allow. Both make a `decided:` entry that names nothing dangerous: a
//! misspelt path would pin, tune or narrow a value that does not exist, and
//! the value the author meant would go on being set by hand.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-decision-for-nothing` | a `decided:` key is not a place the deployment group declares; or no line of the merged deployment writes it and no package's `fill-in` names it; or an `inputs:` path is not a place the deployment group declares; or `by:` names no change that `writes` exactly that key |
//! | `serving/a-free-value-held-to-nothing` | a `how: free` decision's `within:` is not one margin above 0 and at most 0.25, or its `for:` is not a promise the deployment makes under `promises:` |
//! | `serving/bound-at-wider-than-the-engine` | `decided.<path>.bound-at` is later than the latest the value may change: the schema field's `bound-at:` (absent means `start`), and for an engine setting, the `bound-at` the engine's record gives that setting (absent means `start`) |
//!
//! # Why each one is Rust
//!
//! - **A decision for nothing.** The keys of `decided:` are paths through the
//!   deployment, with map keys as wildcards (`pools.<pool>.unit.parallel.<way>`).
//!   `key-names:` checks a key against one map's keys, never against a path.
//!   The paths are walked through the SCHEMA as it is loaded — the
//!   `deployment` group and the groups its fields name — so a field added to
//!   the schema is a place a decision may name by existing, and no table of
//!   paths is kept here.
//! - **Bind time.** The ceiling is the smaller of two facts in two files: the
//!   schema's per-field default and, for a setting, the token in the engine's
//!   record (read through [`capability::lookup`]). The order of the four bind
//!   times is read from the `&bind-times` list in `spec/schema.yaml`, which
//!   `decision.bound-at` carries and `setting-token.bound-at` aliases.
//!
//! A setting has no schema default of its own: `pool.settings` is a set of
//! neutral names, and which of them an engine can change while serving is a
//! fact of that engine. So the ceiling of `pools.<pool>.settings.<name>` is
//! the engine's word, read the same way (absent means `start`). An engine with
//! no record, or a setting its record does not list, decides nothing here; the
//! name itself is held to the record by the records rules.
//!
//! `unit.may-change-live` (docs/101 §4.3) is not declared, so strict decoding
//! refuses it as an unknown field: bind time has one writer.

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node, Value};
use pact_schema::{Group, Schema, Ty};

use super::capability::{self, Lookup};
use super::{Catalogue, Resolved, at, decide_on, span_of, text_of, words};

const FOR_NOTHING: &str = "serving/a-decision-for-nothing";
const WIDER: &str = "serving/bound-at-wider-than-the-engine";
const FREE: &str = "serving/a-free-value-held-to-nothing";

/// The widest margin a free value may be from the best plan (docs/101 §4.10).
const WIDEST_MARGIN: f64 = 0.25;

/// The bind time a field has when nothing says otherwise (docs/102 §4.4).
const START: &str = "start";

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Resolved], diags: &mut Diagnostics) {
    let order = bind_order(cat.schema);
    for deployment in resolved {
        let Some(decided) = deployment.node.get("decided").and_then(Node::as_map) else {
            continue;
        };
        for (key, entry) in decided.iter() {
            check_one(cat, deployment, key.trim(), &entry.node, &entry.key_span, &order, diags);
        }
    }
}

/// The four bind times, earliest first, as `decision.bound-at` lists them.
fn bind_order(schema: &Schema) -> Vec<String> {
    let listed = schema
        .group("decision")
        .and_then(|g| g.fields.iter().find(|f| f.name == "bound-at"))
        .map(|f| match &f.ty {
            Ty::OneOf(words) => words.clone(),
            _ => Vec::new(),
        })
        .unwrap_or_default();
    if listed.is_empty() {
        vec![START.to_string()]
    } else {
        listed
    }
}

fn check_one(
    cat: &Catalogue,
    deployment: &Resolved,
    path: &str,
    decision: &Node,
    key_at: &Span,
    order: &[String],
    diags: &mut Diagnostics,
) {
    let name = &deployment.name;
    let Some(place) = place_of(cat.schema, path) else {
        diags.push(Diagnostic::error(
            FOR_NOTHING,
            key_at.clone(),
            format!(
                "The deployment '{name}' decides '{path}', and a deployment has no such place. \
                 A decision is keyed by where the value is written, so this one decides nothing \
                 and the value meant goes on being set by hand."
            ),
            format!(
                "Key it by the path of a line this deployment writes, one name per level and the \
                 names you chose for pools, work and kept state in between — \
                 `pools.readers.unit.parallel.tp`. {}",
                nearest(cat.schema, path)
            ),
        ));
        return;
    };

    if at(&deployment.node, path).is_none() && !a_fill_in_names(cat, &deployment.node, path) {
        diags.push(Diagnostic::error(
            FOR_NOTHING,
            key_at.clone(),
            format!(
                "The deployment '{name}' decides '{path}', and nothing in it writes '{path}' — \
                 not the deployment, and not a `fill-in` of a package it uses. A decision about a \
                 value nobody sets decides nothing."
            ),
            format!(
                "Write the value at `{path}` in the deployment, or take the `{path}:` entry out \
                 of `decided:`."
            ),
        ));
    }

    for input in decision.get("inputs").map(list_items).unwrap_or_default() {
        let Some(said) = text_of(input) else { continue };
        if place_of(cat.schema, &said).is_none() {
            diags.push(Diagnostic::error(
                FOR_NOTHING,
                input.span.clone(),
                format!(
                    "The decision on '{path}' in '{name}' is computed from '{said}', and a \
                     deployment has no such place, so nothing says what it is computed from."
                ),
                format!(
                    "Name the line it is computed from by its path in the deployment — \
                     `expects.turns.gap`. {}",
                    nearest(cat.schema, &said)
                ),
            ));
        }
    }

    if decision.get("how").and_then(text_of).as_deref() == Some("free") {
        check_free(cat, deployment, path, decision, key_at, diags);
    }

    if let Some(by) = decision.get("by").and_then(text_of) {
        check_by(deployment, path, &by, decision, key_at, diags);
    }

    if let Some(narrowed) = decision.get("bound-at").and_then(text_of) {
        check_bound_at(cat, deployment, path, &place, &narrowed, decision, order, diags);
    }
}

/// A free value is any value within a margin of the best plan for one
/// promise (docs/101 §4.10): the margin is one figure, 0 < ε ≤ 0.25, and the
/// promise is one the deployment makes. That both are written at all is the
/// schema's `needed-when:`.
fn check_free(
    cat: &Catalogue,
    deployment: &Resolved,
    path: &str,
    decision: &Node,
    key_at: &Span,
    diags: &mut Diagnostics,
) {
    let name = &deployment.name;
    if let Some(within) = decision.get("within") {
        let margins: Vec<Option<f64>> = list_items(within)
            .iter()
            .map(|n| text_of(n).and_then(|t| t.trim().parse::<f64>().ok()))
            .collect();
        let fits = matches!(margins.as_slice(), [Some(e)] if *e > 0.0 && *e <= WIDEST_MARGIN);
        if !fits {
            diags.push(Diagnostic::error(
                FREE,
                span_of(decision, "within").unwrap_or_else(|| key_at.clone()),
                format!(
                    "The free value at '{path}' in '{name}' is held within {}, and a free value is \
                     held by one margin from the best plan, above 0 and at most {WIDEST_MARGIN}. \
                     Any other margin lets the planner pick a value that is not near the best.",
                    super::resolve::shown(within)
                ),
                "Write one margin, as a share of the best plan's figure — `within: [0.05]` — \
                 or say `how: tuned` with `within: [low, high]` if these are bounds."
                    .to_string(),
            ));
        }
    }
    let Some(promise) = decision.get("for").and_then(text_of) else {
        return;
    };
    let promises = cat.schema.group("serving-promise").map(|g| {
        g.fields
            .iter()
            .map(|f| f.name.clone())
            .filter(|f| f != "statistic")
            .collect::<Vec<_>>()
    });
    let made = deployment.node.get("promises").and_then(Node::as_map);
    let is_made = made.is_some_and(|m| m.contains_key(promise.trim()));
    if is_made && promise.trim() != "statistic" {
        return;
    }
    let said = if made.is_some() {
        let list: Vec<String> = made
            .into_iter()
            .flatten()
            .map(|(k, _)| k.clone())
            .filter(|k| k != "statistic")
            .collect();
        format!("the promises it makes are {}", quoted(&list))
    } else {
        "it makes no promise under `promises:`".to_string()
    };
    let known = promises.unwrap_or_default();
    diags.push(Diagnostic::error(
        FREE,
        span_of(decision, "for").unwrap_or_else(|| key_at.clone()),
        format!(
            "The free value at '{path}' in '{name}' is chosen for '{}', and {said}. A free value \
             is near the best plan for one promise; with no such promise, nothing says what \
             'best' means.",
            promise.trim()
        ),
        format!(
            "Name one of this deployment's promises — one of {} — and write it under \
             `promises:`.",
            quoted(&known)
        ),
    ));
}

fn quoted(names: &[String]) -> String {
    if names.is_empty() {
        return "none".to_string();
    }
    names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `by:` names the change that sets a tuned value, by what it `does`; that
/// change has to write exactly this path (docs/101 §4.10).
fn check_by(deployment: &Resolved, path: &str, by: &str, decision: &Node, key_at: &Span, diags: &mut Diagnostics) {
    let name = &deployment.name;
    let changes: Vec<&Node> = deployment.node.get("changes").map(list_items).unwrap_or_default();
    let named: Vec<&Node> = changes
        .iter()
        .copied()
        .filter(|c| c.get("does").and_then(text_of).as_deref() == Some(by))
        .collect();
    if named.iter().any(|c| c.get("writes").and_then(text_of).as_deref() == Some(path)) {
        return;
    }
    let at = span_of(decision, "by").unwrap_or_else(|| key_at.clone());
    let (message, fix) = match named.first().and_then(|c| c.get("writes").and_then(text_of)) {
        Some(other) => (
            format!(
                "The decision on '{path}' in '{name}' says the change '{by}' sets it, and that \
                 change writes '{other}'. A tuned value has one writer, and it is the change that \
                 writes exactly that line."
            ),
            format!(
                "Point `by:` at the change whose `writes:` is `{path}`, or make the change \
                 '{by}' write `{path}`."
            ),
        ),
        None if named.is_empty() => (
            format!(
                "The decision on '{path}' in '{name}' says the change '{by}' sets it, and no \
                 change under `changes:` does '{by}'."
            ),
            format!(
                "Name a change this deployment lists under `changes:` by what it `does`, and \
                 give that change `writes: {path}`."
            ),
        ),
        None => (
            format!(
                "The decision on '{path}' in '{name}' says the change '{by}' sets it, and that \
                 change does not say what it writes."
            ),
            format!("Give the change '{by}' the line `writes: {path}`."),
        ),
    };
    diags.push(Diagnostic::error(FOR_NOTHING, at, message, fix));
}

#[allow(clippy::too_many_arguments)]
fn check_bound_at(
    cat: &Catalogue,
    deployment: &Resolved,
    path: &str,
    place: &Place,
    narrowed: &str,
    decision: &Node,
    order: &[String],
    diags: &mut Diagnostics,
) {
    let rank = |when: &str| order.iter().position(|o| o == when);
    // A word that is not a bind time is the schema's refusal, not this one.
    let Some(asked) = rank(narrowed) else { return };
    let at = span_of(decision, "bound-at").unwrap_or_else(|| decision.span.clone());
    let name = &deployment.name;

    match &place.setting {
        None => {
            let ceiling = place.bound_at.as_deref().unwrap_or(START);
            let Some(allowed) = rank(ceiling) else { return };
            if asked > allowed {
                diags.push(Diagnostic::error(
                    WIDER,
                    at,
                    format!(
                        "The deployment '{name}' lets '{path}' change at `{narrowed}`, and the \
                         specification lets '{field}' change at `{ceiling}` at the latest. A \
                         deployment may only narrow when a value is bound, never widen it.",
                        field = place.field
                    ),
                    fix_for(path, ceiling),
                ));
            }
        }
        Some((owner, setting)) => {
            let Some(engine) = at_text(&deployment.node, &format!("{owner}.engine")) else {
                return;
            };
            let token = match capability::lookup(cat, &engine, "settings", setting) {
                Lookup::Listed(token) => token,
                Lookup::NotListed | Lookup::NoRecord => return,
            };
            let ceiling = token
                .node
                .get("bound-at")
                .and_then(text_of)
                .unwrap_or_else(|| START.to_string());
            let Some(allowed) = rank(&ceiling) else { return };
            if asked > allowed {
                let said = if token.node.get("bound-at").is_some() {
                    format!("the engine '{engine}' says '{setting}' is bound at `{ceiling}`")
                } else {
                    format!("the engine '{engine}' says nothing about when '{setting}' is bound, which means `{START}`")
                };
                diags.push(decide_on(
                    token.basis,
                    Diagnostic::error(
                        WIDER,
                        at,
                        format!(
                            "The deployment '{name}' lets '{path}' change at `{narrowed}`, and \
                             {said}. A deployment may only narrow when a value is bound, never \
                             widen what the engine allows."
                        ),
                        fix_for(path, &ceiling),
                    ),
                ));
            }
        }
    }
}

fn fix_for(path: &str, ceiling: &str) -> String {
    format!(
        "Write `bound-at: {ceiling}` under `{path}:` in `decided:`, or leave `bound-at:` out — \
         the value is then bound when the field and the engine say it is."
    )
}

/// Where a path through a deployment lands in the schema.
pub(crate) struct Place {
    /// `<group>.<field>` of the last field the path names.
    pub field: String,
    /// The latest `bound-at:` on the way down: a value inside a field bound
    /// `live` is bound `live` too, unless a field nearer it says otherwise.
    pub bound_at: Option<String>,
    /// For a path into an engine's settings: the path of the part that names
    /// the engine (`pools.readers`), and the setting's neutral name.
    pub setting: Option<(String, String)>,
}

/// Walk `path` from the `deployment` group through the schema. A map's key
/// is any name; a list's item is a whole number. `None` when the path names
/// no place.
pub(crate) fn place_of(schema: &Schema, path: &str) -> Option<Place> {
    let segments: Vec<&str> = path.split('.').map(str::trim).collect();
    if segments.iter().any(|s| s.is_empty()) {
        return None;
    }
    let mut group: &Group = schema.group("deployment")?;
    let mut place = Place {
        field: String::new(),
        bound_at: None,
        setting: None,
    };
    let mut i = 0;
    loop {
        let field = group.fields.iter().find(|f| f.name == segments[i])?;
        place.field = format!("{}.{}", group.name, field.name);
        if field.bound_at.is_some() {
            place.bound_at.clone_from(&field.bound_at);
        }
        i += 1;
        let mut ty = &field.ty;
        loop {
            if i == segments.len() {
                return Some(place);
            }
            match ty {
                Ty::Group(next) => {
                    group = schema.group(next)?;
                    break;
                }
                Ty::MapOf(inner) if is_a_value(inner) => {
                    // The rest is one key, which may itself hold dots
                    // (`memory.device-fraction`).
                    if group.fields.iter().any(|f| f.name == "engine") && field.name == "settings" {
                        place.setting = Some((segments[..i - 1].join("."), segments[i..].join(".")));
                    }
                    return Some(place);
                }
                Ty::MapOf(inner) => {
                    i += 1;
                    ty = inner;
                }
                Ty::ListOf(inner) => {
                    segments[i].parse::<usize>().ok()?;
                    i += 1;
                    ty = inner;
                }
                _ => return None,
            }
        }
    }
}

/// A type that holds one value rather than further named places.
fn is_a_value(ty: &Ty) -> bool {
    !matches!(ty, Ty::Group(_) | Ty::MapOf(_) | Ty::ListOf(_))
}

/// The fields that are there at the point a path stops naming anything, so a
/// misspelling is answered with what it could have been.
fn nearest(schema: &Schema, path: &str) -> String {
    let segments: Vec<&str> = path.split('.').map(str::trim).collect();
    for cut in (0..segments.len()).rev() {
        let prefix = segments[..cut].join(".");
        let group = if cut == 0 {
            schema.group("deployment")
        } else {
            match place_of(schema, &prefix) {
                Some(p) => group_after(schema, &p.field),
                None => continue,
            }
        };
        let Some(group) = group else { continue };
        let names: Vec<&str> = group.fields.iter().map(|f| f.name.as_str()).collect();
        let at = if prefix.is_empty() { "the top of a deployment".to_string() } else { format!("`{prefix}`") };
        return format!("At {at} the places are: {}.", names.join(", "));
    }
    String::new()
}

/// The group a `<group>.<field>` leads into, when it leads straight into one.
fn group_after<'a>(schema: &'a Schema, field: &str) -> Option<&'a Group> {
    let (group, name) = field.split_once('.')?;
    match &schema.group(group)?.fields.iter().find(|f| f.name == name)?.ty {
        Ty::Group(next) => schema.group(next),
        _ => None,
    }
}

/// Whether a `fill-in` of a package the deployment uses names `path`, once
/// the package's role names are replaced by the names the deployment binds.
fn a_fill_in_names(cat: &Catalogue, deployment: &Node, path: &str) -> bool {
    let wanted: Vec<&str> = path.split('.').map(str::trim).collect();
    for used in deployment.get("uses").map(list_items).unwrap_or_default() {
        let (Some(package), Some(version)) = (
            used.get("package").and_then(text_of),
            used.get("version").and_then(text_of),
        ) else {
            continue;
        };
        let Some(published) = cat.packages(&package, &version) else { continue };
        let roles: Option<&Map> = used.get("roles").and_then(Node::as_map);
        for fill in published.get("fill-in").map(list_items).unwrap_or_default() {
            let Some(written) = fill.get("path").and_then(text_of) else { continue };
            let segments: Vec<&str> = written.split('.').map(str::trim).collect();
            if segments.len() == wanted.len()
                && segments.iter().zip(&wanted).all(|(s, w)| {
                    s == w
                        || roles
                            .and_then(|r| r.get(*s))
                            .is_some_and(|bound| words(Some(&bound.node)).iter().any(|b| b == *w))
                })
            {
                return true;
            }
        }
    }
    false
}

fn list_items(node: &Node) -> Vec<&Node> {
    match &node.value {
        Value::List(items) => items.iter().collect(),
        _ => vec![node],
    }
}

fn at_text(node: &Node, path: &str) -> Option<String> {
    at(node, path).and_then(text_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Schema {
        let text = include_str!("../../../../spec/schema.yaml");
        let mut diags = Diagnostics::new();
        pact_schema::from_doc::schema_from_yaml(text, &mut diags)
    }

    #[test]
    fn a_path_walks_through_map_keys_lists_and_settings() {
        let s = schema();
        let tp = place_of(&s, "pools.readers.unit.parallel.tp").expect("a layout line");
        assert_eq!(tp.field, "unit.parallel");
        assert!(tp.setting.is_none());
        let after = place_of(&s, "keeps.conversations.forgets.after").expect("a forgetting line");
        assert_eq!(after.bound_at.as_deref(), Some("live"));
        let ratio = place_of(&s, "replicas.ratio.0.at-least").expect("a ratio line");
        assert_eq!(ratio.bound_at.as_deref(), Some("live"), "bound with the list it is in");
        let setting = place_of(&s, "pools.writers.settings.memory.device-fraction").expect("a setting");
        assert_eq!(
            setting.setting,
            Some(("pools.writers".to_string(), "memory.device-fraction".to_string()))
        );
        assert!(place_of(&s, "pools.readers.unit.parallel").is_some());
        assert!(place_of(&s, "pools.readers.unit.paralel.tp").is_none());
        assert!(place_of(&s, "expects.turns.gaps").is_none());
        assert!(place_of(&s, "replicas.ratio.first").is_none());
        assert!(place_of(&s, "pools..unit").is_none());
    }

    #[test]
    fn the_bind_times_are_read_from_the_schema_in_order() {
        assert_eq!(bind_order(&schema()), ["start", "live", "request", "step"]);
    }
}
