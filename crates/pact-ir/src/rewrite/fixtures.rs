//! Holding a rewrite to its fixtures (S3; plan §4.3).
//!
//! For each `fixtures:` pair of a rewrite record:
//!
//! 1. the IR of `before` (built from its resolved deployment alone) gives
//!    **exactly one** candidate of this rewrite. A fixture fixes the shape,
//!    not the load: every measured condition is taken to hold and listed in
//!    [`FixtureVerdict::assumed`]; every fact condition is read;
//! 2. the catalogue with that candidate's patch laid over it
//!    ([`super::apply`]) **checks clean** (no error), as `pact check` would
//!    check it;
//! 3. the IR of the patched `before` **equals** the IR of `after`, modulo the
//!    deployment's name: the multisets of nodes and of hyperedges are equal,
//!    each compared by its content with its id, signature, provenance and
//!    legality left out and the deployment's name written `<d>` wherever it
//!    stands whole — in an id, in a figure's source (`deployments/<d>`) —
//!    ([`differences`]).

use std::collections::BTreeMap;

use pact_diag::Diagnostics;
use pact_loader::serving::resolved::ids::encode;
use pact_loader::serving::resolved::json::digest_of;
use pact_loader::serving::{Catalogue, Checked, check_loaded, resolve};
use pact_schema::Schema;
use serde_json::Value;

use super::enumerate::{Load, enumerate_with};
use super::{FixtureVerdict, RewriteRecord};
use crate::build::{Inputs, build};
use crate::ir::Ir;

pub(super) fn fixtures(checked: &Checked, schema: &Schema, builtin_models: &str) -> Vec<FixtureVerdict> {
    let cat = checked.catalogue();
    let (records, _) = super::records(&cat);
    let mut out = Vec::new();
    for record in &records {
        for (before, after) in &record.fixtures {
            out.push(one(checked, &cat, schema, builtin_models, record, before, after));
        }
    }
    out
}

/// The IR of deployment `name` of `cat`, from its resolved form alone.
fn ir_of(cat: &Catalogue, name: &str) -> Result<Ir, String> {
    let merged = resolve::merged(cat).into_iter().find(|m| m.name == name).ok_or_else(|| format!("the catalogue has no deployment '{name}'"))?;
    let rd = pact_loader::serving::resolved::resolve(cat, &merged, None)
        .map_err(|d| format!("'{name}' does not resolve: {}", d.iter().map(|x| x.message.clone()).collect::<Vec<_>>().join(" ")))?;
    Ok(build(&Inputs::new(*cat, &rd)))
}

fn one(checked: &Checked, cat: &Catalogue, schema: &Schema, builtin_models: &str, record: &RewriteRecord, before: &str, after: &str) -> FixtureVerdict {
    let mut v = FixtureVerdict {
        rewrite: record.name.clone(),
        before: before.to_string(),
        after: after.to_string(),
        candidates: Vec::new(),
        assumed: record.applies_when.iter().filter(|c| c.metric.is_some()).map(super::Condition::text).collect(),
        patch: None,
        differences: Vec::new(),
        holds: false,
    };
    let ir_before = match ir_of(cat, before) {
        Ok(ir) => ir,
        Err(why) => {
            v.differences.push(why);
            return v;
        }
    };
    let found = enumerate_with(&ir_before, cat, std::slice::from_ref(record), &[], Load::Assumed);
    v.candidates = found.iter().map(|c| c.id.clone()).collect();
    let [candidate] = found.as_slice() else {
        v.differences.push(format!("'{}' gives {} candidates on '{before}', and a fixture's `before` must give exactly one", record.name, found.len()));
        return v;
    };
    v.patch = Some(candidate.patch.clone());
    let patched = match super::apply(&checked.authored, &candidate.patch) {
        Ok(n) => n,
        Err(r) => {
            v.differences.push(format!("its patch does not apply: {} ({})", r.fact, r.rule));
            return v;
        }
    };
    let again = check_loaded(&checked.root, patched, Diagnostics::new(), schema, builtin_models);
    if again.diags.has_errors() {
        for d in again.diags.items().iter().filter(|d| d.severity == pact_diag::Severity::Error) {
            v.differences.push(format!("the patched catalogue does not check: {} ({}:{}): {}", d.rule, d.span.file, d.span.line, d.message));
        }
        return v;
    }
    let (ir_patched, ir_after) = match (ir_of(&again.catalogue(), before), ir_of(cat, after)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(why), _) | (_, Err(why)) => {
            v.differences.push(why);
            return v;
        }
    };
    v.differences = differences(&ir_patched, &ir_after);
    v.holds = v.differences.is_empty();
    v
}

/// What tells two IRs apart, modulo their deployments' names: each node or
/// hyperedge one holds more often than the other, by its content. Empty when
/// they are the same graph.
pub(super) fn differences(a: &Ir, b: &Ir) -> Vec<String> {
    let mut names = [a.deployment.as_str(), b.deployment.as_str()];
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let tally = |ir: &Ir| -> BTreeMap<String, (usize, String)> {
        let mut t: BTreeMap<String, (usize, String)> = BTreeMap::new();
        let nodes = ir.nodes.iter().map(|n| (n.id.clone(), n.to_json(), ["id", "sig", "provenance", "legality"].as_slice()));
        let edges = ir.hyperedges.iter().map(|h| (h.id.clone(), h.to_json(), ["id", "provenance"].as_slice()));
        for (id, mut json, drop) in nodes.chain(edges) {
            if let Value::Object(o) = &mut json {
                for k in drop {
                    o.shift_remove(*k);
                }
            }
            let sig = digest_of(&nameless(&json, &names));
            let e = t.entry(sig).or_insert((0, nameless(&Value::String(id), &names).as_str().unwrap_or_default().to_string()));
            e.0 += 1;
        }
        t
    };
    let (ta, tb) = (tally(a), tally(b));
    let mut out = Vec::new();
    for (sig, (n, id)) in &ta {
        let m = tb.get(sig).map_or(0, |x| x.0);
        if *n > m {
            out.push(format!("'{}' holds '{id}' ({sig}) and '{}' does not", a.deployment, b.deployment));
        }
    }
    for (sig, (n, id)) in &tb {
        let m = ta.get(sig).map_or(0, |x| x.0);
        if *n > m {
            out.push(format!("'{}' holds '{id}' ({sig}) and '{}' does not", b.deployment, a.deployment));
        }
    }
    out
}

/// `v` with the deployment's name written `<d>` wherever it stands as a
/// whole name: in an id (`chat-b-pd#pool/x` → `<d>#pool/x`), a file
/// (`deployments/<d>`, `measurements/<d>.yaml`), or alone. A name inside a longer name
/// (`<d>-graphs`) is left as it is.
fn nameless(v: &Value, names: &[&str]) -> Value {
    match v {
        Value::String(s) => {
            let mut t = s.clone();
            for n in names {
                t = whole(&t, n);
                let e = encode(n);
                if e != *n {
                    t = whole(&t, &e);
                }
            }
            Value::String(t)
        }
        Value::Array(items) => Value::Array(items.iter().map(|i| nameless(i, names)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (nameless(&Value::String(k.clone()), names).as_str().unwrap_or_default().to_string(), nameless(x, names))).collect()),
        _ => v.clone(),
    }
}

/// `text` with each occurrence of `name` that no name character (a letter,
/// a digit, `-` or `_`) touches on either side written `<d>`.
fn whole(text: &str, name: &str) -> String {
    if name.is_empty() {
        return text.to_string();
    }
    let part = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (i, _) in text.match_indices(name) {
        if i < from {
            continue;
        }
        let end = i + name.len();
        if part(text[..i].chars().last()) || part(text[end..].chars().next()) {
            continue;
        }
        out.push_str(&text[from..i]);
        out.push_str("<d>");
        from = end;
    }
    out.push_str(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: replacing every occurrence (not a whole name only)
    /// turns `chat-b-pd-graphs` into `<d>-graphs` and fails the second
    /// assertion.
    #[test]
    fn a_name_is_replaced_only_where_it_stands_whole() {
        assert_eq!(whole("deployments/chat-b-pd: measurements/chat-b-pd.yaml chat-b-pd#pool/x", "chat-b-pd"), "deployments/<d>: measurements/<d>.yaml <d>#pool/x");
        assert_eq!(whole("chat-b-pd-graphs and xchat-b-pd", "chat-b-pd"), "chat-b-pd-graphs and xchat-b-pd");
        assert_eq!(whole("chat-b-pd", "chat-b-pd"), "<d>");
    }
}
