//! Reading `rewrites/<name>.yaml` into [`RewriteRecord`]s (S3).
//!
//! A record is read only when nothing refuses it: the schema's `rewrite`
//! group and every rule of `pact_loader::serving::rewrites` (the same rules
//! `pact check` runs). A record either refuses is left out, and each error
//! comes back as a refusal under its own rule, so the matcher never sees an
//! IR-only rewrite, an unnarrowed match or a bound name that is arithmetic.

use std::collections::BTreeMap;

use pact_diag::{Diagnostics, Severity};
use pact_doc::{Node, Value};
use pact_loader::serving::rewrites::{COMPARISONS, check_one};
use pact_loader::serving::{Catalogue, text_of};

use super::{Compare, Condition, RewriteRecord};
use crate::Refusal;
use crate::ir::Obligation;

pub(super) fn records(cat: &Catalogue) -> (Vec<RewriteRecord>, Vec<Refusal>) {
    let mut out = Vec::new();
    let mut refused = Vec::new();
    for (name, entry) in cat.root.get("rewrites").and_then(Node::as_map).into_iter().flatten() {
        let mut diags = Diagnostics::new();
        if cat.schema.group("rewrite").is_some() {
            cat.schema.validate(&entry.node, "rewrite", &mut diags);
        }
        check_one(cat, name, &entry.node, &mut diags);
        let errors: Vec<_> = diags.items().iter().filter(|d| d.severity == Severity::Error).collect();
        if errors.is_empty()
            && let Some(record) = read(name, &entry.node)
        {
            out.push(record);
            continue;
        }
        if errors.is_empty() {
            refused.push(not_read(name, &entry.node));
        }
        for d in errors {
            let mut r = Refusal::new(
                d.rule,
                format!("rewrite '{name}': {}", d.message),
                "a rewrite record every rule admits",
                "a record a rule refuses, left out of what is matched",
                d.fix.clone(),
            );
            r.path = Some(format!("rewrites.{name}"));
            r.at = Some(format!("{}:{}:{}", d.span.file, d.span.line, d.span.col));
            refused.push(r);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    refused.sort_by(|a, b| (a.rule, &a.path, &a.fact).cmp(&(b.rule, &b.path, &b.fact)));
    (out, refused)
}

fn not_read(name: &str, node: &Node) -> Refusal {
    let mut r = Refusal::new(
        pact_loader::serving::rewrites::NOT_ONE_ATOM,
        format!("rewrite '{name}' does not read as a rewrite: a field it needs is not the sort of value it should be"),
        "a match, one-atom conditions and a patch",
        "a record that does not read",
        "Run `pact check` on the catalogue and fix what it says.",
    );
    r.path = Some(format!("rewrites.{name}"));
    r.at = Some(node.span.file.to_string());
    r
}

fn texts(node: Option<&Node>) -> BTreeMap<String, String> {
    node.and_then(Node::as_map).into_iter().flatten().filter_map(|(k, e)| text_of(&e.node).map(|v| (k.clone(), v))).collect()
}

fn yes(node: &Node) -> Option<bool> {
    match &node.value {
        Value::Bool(b) => Some(*b),
        _ => match text_of(node)?.as_str() {
            "yes" | "true" | "on" => Some(true),
            "no" | "false" | "off" => Some(false),
            _ => None,
        },
    }
}

fn condition(atom: &Node) -> Option<Condition> {
    let compare = COMPARISONS.iter().find_map(|c| {
        let v = atom.get(c)?;
        Some(match *c {
            "more-than" => Compare::MoreThan(text_of(v)?),
            "less-than" => Compare::LessThan(text_of(v)?),
            "is" => Compare::Is(text_of(v)?),
            _ => Compare::Present(yes(v)?),
        })
    })?;
    let t = |k: &str| atom.get(k).and_then(text_of);
    Some(Condition { fact: t("fact"), metric: t("metric"), statistic: t("statistic"), at: t("at"), over: t("over"), compare })
}

/// One record, read. `None` when a field it needs does not read.
fn read(name: &str, r: &Node) -> Option<RewriteRecord> {
    let applies_when = r.get("applies-when")?.as_list()?.iter().map(condition).collect::<Option<Vec<_>>>()?;
    let within = r.get("within").and_then(text_of).and_then(|w| w.parse::<f64>().ok());
    let obligation = Obligation::from_word(&r.get("obligation").and_then(text_of).unwrap_or_else(|| "approximate".to_string()), within)?;
    let fixtures = r
        .get("fixtures")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .map(|f| Some((f.get("before").and_then(text_of)?, f.get("after").and_then(text_of)?)))
        .collect::<Option<Vec<_>>>()?;
    Some(RewriteRecord {
        name: name.to_string(),
        status: r.get("status").and_then(text_of).unwrap_or_else(|| "released".to_string()),
        matches: r.get("matches")?.to_json(),
        binds: texts(r.get("binds")),
        applies_when,
        produces: r.get("produces")?.to_json(),
        obligation,
        meters: texts(r.get("meters")),
        origin: texts(r.get("origin")),
        decomposes: r.get("decomposes").and_then(text_of),
        fixtures,
    })
}
