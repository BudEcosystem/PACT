//! Laying a patch over the catalogue, in memory (S3).
//!
//! The patch is merged (RFC 7386, `pact_loader::serving::ladder::merge_patch`:
//! a map merges key by key, `null` removes a key, anything else — a list too
//! — replaces what was there; but a binding's `binds:` is keyed by `agent`,
//! so an entry merges into that agent's line and the others stay) over the
//! one document it is written into:
//!
//! | `into` | The document | Where in the catalogue node |
//! |---|---|---|
//! | `deployment` | the deployment named by the target, or the package fixture `<package>@<version>/<fixture>` | `deployments.<d>`, `packages.<p>.<v>.fixtures.<f>` |
//! | `record` | the record `<subject>/<name>` | `records.<subject>.<name>` |
//! | `binding` | the binding named by the target | `bindings.<b>` |
//! | `workspace` | the workspace document itself, given as the node | its root |
//!
//! A target the node does not hold is refused
//! ([`super::A_PATCH_WHOSE_TARGET_IS_NOT_THERE`]): a patch never creates the
//! document it changes. Nothing is written anywhere: the patched node is
//! returned.

use pact_diag::Span;
use pact_doc::{Entry, Map, Node, Value};
use pact_loader::serving::ladder::merge_patch;

use super::{A_PATCH_WHOSE_TARGET_IS_NOT_THERE, Into as Target, Patch};
use crate::Refusal;

#[allow(clippy::result_large_err)]
pub(super) fn apply(catalogue: &Node, patch: &Patch) -> Result<Node, Refusal> {
    let body = node_of(&patch.body, &Span::whole_file(format!("a patch into {} '{}'", patch.into.word(), patch.target)));
    if body.as_map().is_none() {
        return Err(refusal(patch, "a patch that is a set of fields", "a patch that is not"));
    }
    if patch.into == Target::Workspace {
        return if catalogue.as_map().is_some() {
            Ok(merge_patch(catalogue, &body))
        } else {
            Err(refusal(patch, "a workspace document", "a value that is no document"))
        };
    }
    let path = path_of(patch).ok_or_else(|| refusal(patch, "a target written as that sort of target names one", "a target that does not read"))?;
    let mut out = catalogue.clone();
    let Some(target) = at_mut(&mut out, &path) else {
        return Err(refusal(patch, "the document it is written into", "no such document in the catalogue"));
    };
    let body = if patch.into == Target::Binding { by_agent(target, body) } else { body };
    *target = merge_patch(target, &body);
    Ok(out)
}

/// A binding patch's `binds:` merged into the binding's own, agent by agent:
/// an entry for an agent the binding binds is merged into that agent's line
/// (RFC 7386), any other is added — so a patch that writes one agent's
/// `served-as` leaves every other agent's line as it is. A list keyed by its
/// entries' `agent:` is a keyed list, never replaced whole.
fn by_agent(binding: &Node, mut body: Node) -> Node {
    let agent = |n: &Node| n.get("agent").and_then(pact_loader::serving::text_of);
    let Some(written) = body.get("binds").and_then(Node::as_list).map(<[Node]>::to_vec) else {
        return body;
    };
    if written.iter().any(|w| agent(w).is_none()) {
        return body;
    }
    let mut merged: Vec<Node> = binding.get("binds").and_then(Node::as_list).map(<[Node]>::to_vec).unwrap_or_default();
    for w in written {
        match merged.iter_mut().find(|m| agent(m) == agent(&w)) {
            Some(m) => *m = merge_patch(m, &w),
            None => merged.push(w),
        }
    }
    if let Some(m) = body.as_map_mut()
        && let Some(e) = m.get_mut("binds")
    {
        e.node = Node::new(Value::List(merged), e.node.span.clone());
    }
    body
}

/// The keys leading to the patched document.
fn path_of(patch: &Patch) -> Option<Vec<String>> {
    let t = patch.target.trim();
    if t.is_empty() {
        return None;
    }
    Some(match patch.into {
        Target::Deployment => match t.split_once('@') {
            Some((package, rest)) => {
                let (version, fixture) = rest.split_once('/')?;
                ["packages", package, version, "fixtures", fixture].map(str::to_string).to_vec()
            }
            None => vec!["deployments".to_string(), t.to_string()],
        },
        Target::Record => {
            let (subject, name) = t.split_once('/')?;
            ["records", subject, name].map(str::to_string).to_vec()
        }
        Target::Binding => vec!["bindings".to_string(), t.to_string()],
        Target::Workspace => Vec::new(),
    })
}

fn at_mut<'a>(node: &'a mut Node, path: &[String]) -> Option<&'a mut Node> {
    let mut here = node;
    for key in path {
        here = &mut here.as_map_mut()?.get_mut(key.as_str())?.node;
    }
    here.as_map().is_some().then_some(here)
}

fn refusal(patch: &Patch, wanted: &str, available: &str) -> Refusal {
    let mut r = Refusal::new(
        A_PATCH_WHOSE_TARGET_IS_NOT_THERE,
        format!("a patch into {} '{}' ({})", patch.into.word(), patch.target, patch.digest),
        wanted,
        available,
        "Propose the patch against the catalogue that holds its target; a patch never creates the document it changes.",
    );
    r.path = Some(patch.target.clone());
    r
}

/// A JSON value as a document, every line at `span`.
fn node_of(v: &serde_json::Value, span: &Span) -> Node {
    use serde_json::Value as J;
    let value = match v {
        J::Null => Value::Null,
        J::Bool(b) => Value::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap_or_default()),
        },
        J::String(s) => Value::Str(s.clone()),
        J::Array(items) => Value::List(items.iter().map(|i| node_of(i, span)).collect()),
        J::Object(o) => {
            let mut m = Map::new();
            for (k, x) in o {
                m.insert(k.clone(), Entry { key_span: span.clone(), node: node_of(x, span) });
            }
            Value::Map(m)
        }
    };
    Node::new(value, span.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: [`node_of`] reading every number as a float fails
    /// the first assertion (the merged document would say `8.0`).
    #[test]
    fn a_json_value_becomes_the_document_it_says() {
        let span = Span::whole_file("t");
        let n = node_of(&serde_json::json!({"a": 8, "b": [true, "x"], "c": null, "d": 0.5}), &span);
        assert_eq!(n.to_json(), serde_json::json!({"a": 8, "b": [true, "x"], "c": null, "d": 0.5}));
    }
}
