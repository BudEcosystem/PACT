//! **A model an agent pins: an id, or the id with the host's own name for it.**
//!
//! `model:` is one id or an ordered fallback list of them (02P A2). An entry
//! may also be `{id: <id>, alias: <name>}`: the same id, with the name the
//! host that wrote the tree gives what serves it — a deployment, an endpoint.
//! A plain id still means exactly what it meant, and the alias is resolved by
//! nothing here: it names something outside the workspace.
//!
//! Every line that reads which models an agent may run on reads them through
//! here, so the second spelling reaches the egress boundary, the catalogue's
//! kinds, the settings a model drops and the grader check exactly as the first
//! does. A reader that took `as_str()` of each entry would see nothing where a
//! `{id, alias}` is written — a model bound past `allow-egress: []` in silence.

use pact_doc::Node;

/// The id an entry of `model:` pins: the entry itself when it is an id, or its
/// `id:` when it is `{id, alias}`. `None` for anything else, which the schema
/// is already refusing.
pub fn id_of(entry: &Node) -> Option<&Node> {
    if entry.as_str().is_some() {
        return Some(entry);
    }
    entry.get("id").filter(|id| id.as_str().is_some())
}

/// The host's name for what serves an entry, when it is `{id, alias}`.
pub fn alias_of(entry: &Node) -> Option<&str> {
    entry
        .get("alias")
        .and_then(Node::as_str)
        .map(str::trim)
        .filter(|a| !a.is_empty())
}

/// Every id a `model:` line pins, in order: one entry or a list of them.
pub fn ids(model: &Node) -> Vec<&Node> {
    crate::workflows::list(model)
        .into_iter()
        .filter_map(id_of)
        .collect()
}

/// The same, as trimmed text.
pub fn id_words(model: &Node) -> Vec<&str> {
    ids(model)
        .into_iter()
        .filter_map(Node::as_str)
        .map(str::trim)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("a.yaml")).unwrap()
    }

    #[test]
    fn both_spellings_pin_the_same_ids_in_order() {
        let plain = parsed("model: [qwen2.5-14b-instruct, qwen2.5-7b-instruct]\n");
        let named = parsed(
            "model:\n  - {id: qwen2.5-14b-instruct, alias: prod-14b}\n  - qwen2.5-7b-instruct\n",
        );
        let lone = parsed("model: qwen2.5-14b-instruct\n");
        let want = vec!["qwen2.5-14b-instruct", "qwen2.5-7b-instruct"];
        assert_eq!(id_words(plain.get("model").unwrap()), want);
        assert_eq!(id_words(named.get("model").unwrap()), want);
        assert_eq!(id_words(lone.get("model").unwrap()), want[..1]);
        let first = &crate::workflows::list(named.get("model").unwrap())[0];
        assert_eq!(alias_of(first), Some("prod-14b"));
    }
}
