//! One vocabulary of quantities (docs/101 §4.12c).
//!
//! The load a planner sizes (`quantities`), the price a caller pays
//! (`quantity-prices`), how much one call may carry (`quantity-counts`) and
//! the rate a deployment promises (`quantity-rates`) are counted in the same
//! sixteen words, so that one quantity means one thing wherever it is written.
//! The words are written once, as the `&quantities` list that
//! `work-kind-token.sized-by` carries; the four groups use them as field names.
//! Nothing but this test ties the four groups to the list, so a seventeenth
//! word added to one place and not the others would load and mean nothing.
//!
//! Mutation, measured: add a field `pixels` to `quantity-counts` in
//! `spec/schema.yaml` and `the_four_groups_and_the_list_hold_the_same_words`
//! fails.

use pact_doc::Node;

fn schema_text() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/schema.yaml")).unwrap()
}

/// The words of the `&quantities` anchor, as written.
fn anchor(text: &str) -> Vec<String> {
    let at = text.find("&quantities [").expect("the &quantities list is written once");
    let rest = &text[at + "&quantities [".len()..];
    let end = rest.find(']').unwrap();
    rest[..end].split(',').map(|w| w.trim().to_string()).collect()
}

fn fields(schema: &Node, group: &str) -> Vec<String> {
    schema
        .get("groups")
        .and_then(|g| g.get(group))
        .and_then(|g| g.get("fields"))
        .and_then(Node::as_map)
        .unwrap_or_else(|| panic!("no group {group}"))
        .keys()
        .cloned()
        .collect()
}

#[test]
fn the_list_is_written_once() {
    let text = schema_text();
    assert_eq!(text.matches("&quantities [").count(), 1, "the list is written once, as an anchor");
    let words = anchor(&text);
    assert_eq!(words.len(), 16, "{words:?}");
    let mut sorted = words.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 16, "a word is written twice: {words:?}");
}

#[test]
fn the_four_groups_and_the_list_hold_the_same_words() {
    let text = schema_text();
    let words = anchor(&text);
    let schema = pact_doc::parse_yaml(&text, camino::Utf8Path::new("spec/schema.yaml")).unwrap();
    for group in ["quantities", "quantity-prices", "quantity-counts", "quantity-rates"] {
        assert_eq!(fields(&schema, group), words, "{group} does not hold the sixteen words in order");
    }
}

#[test]
fn the_checker_reads_the_same_list() {
    let text = schema_text();
    let mut diags = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut diags);
    assert!(!diags.has_errors(), "{}", diags.render());
    assert_eq!(pact_loader::serving::quantities(&schema), anchor(&text));
}
