//! **`keyed-by:`, `bound-at:` and `partial:` mean something, or the
//! specification does not load** (docs/102 §4.4, §5.1, §5.2).
//!
//! Each attribute acts only on a field of the right shape and only in its own
//! words. `keyed-by: [form]` on a list whose entries have no `form` would merge
//! every two packages' entries as one; `bound-at: soon` would read as `start`
//! by default; `partial:` on a line of text would exempt nothing. Each of those
//! is a check the specification claims and nothing makes, which
//! `schema/key-names-without-keys` already refuses for its own attribute.
//!
//! Mutation, measured: delete the call to `check_serving_attributes_say_something`
//! in `Schema::from_node` and the three refusal tests here fail, each loading
//! with no error at all.

use pact_diag::Diagnostics;
use pact_schema::Schema;

fn load(text: &str) -> (Schema, Diagnostics) {
    let mut d = Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(text, &mut d);
    (s, d)
}

fn rules(d: &Diagnostics) -> Vec<&'static str> {
    d.items().iter().map(|x| x.rule).collect()
}

const STEP: &str = "  step:\n    fields:\n      from: {type: text}\n      to: {type: text}\n";

#[test]
fn a_merge_key_is_read_off_the_specification() {
    let (s, d) = load(&format!(
        "groups:\n  route:\n    fields:\n      then:\n        type: list of group:step\n        keyed-by: [from, to]\n{STEP}"
    ));
    assert!(d.is_empty(), "{}", d.render());
    let then = &s.group("route").unwrap().fields[0];
    assert_eq!(then.keyed_by, ["from", "to"]);
}

#[test]
fn a_merge_key_the_entries_do_not_have_is_refused() {
    let (_, d) = load(&format!(
        "groups:\n  route:\n    fields:\n      then:\n        type: list of group:step\n        keyed-by: [from, form]\n{STEP}"
    ));
    assert_eq!(rules(&d), ["schema/keyed-by-names-no-field"], "{}", d.render());
    assert!(d.items()[0].message.contains("'form'"));
    assert!(d.items()[0].fix.contains("problem with the specification itself"));
}

#[test]
fn a_merge_key_on_something_that_is_not_a_list_of_entries_is_refused() {
    let (_, d) = load(&format!(
        "groups:\n  route:\n    fields:\n      then:\n        type: list of text\n        keyed-by: [from]\n{STEP}"
    ));
    assert_eq!(rules(&d), ["schema/keyed-by-on-no-list"], "{}", d.render());
}

#[test]
fn a_bind_time_is_one_of_four() {
    for when in ["start", "live", "request", "step"] {
        let (s, d) = load(&format!(
            "groups:\n  pool:\n    fields:\n      count:\n        type: integer\n        bound-at: {when}\n"
        ));
        assert!(d.is_empty(), "{when}: {}", d.render());
        assert_eq!(s.group("pool").unwrap().fields[0].bound_at.as_deref(), Some(when));
    }
    let (_, d) = load("groups:\n  pool:\n    fields:\n      count:\n        type: integer\n        bound-at: soon\n");
    assert_eq!(rules(&d), ["schema/no-such-bind-time"], "{}", d.render());
}

#[test]
fn partial_on_a_line_of_text_is_refused() {
    let (_, d) = load("groups:\n  package:\n    fields:\n      shape:\n        type: text\n        partial: yes\n");
    assert_eq!(rules(&d), ["schema/partial-on-no-group"], "{}", d.render());
}

#[test]
fn the_shipped_specification_writes_its_merge_keys_where_docs_102_says() {
    let mut d = Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(include_str!("../../../spec/schema.yaml"), &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    let keys = |group: &str, field: &str| -> Vec<String> {
        s.group(group)
            .and_then(|g| g.fields.iter().find(|f| f.name == field))
            .map(|f| f.keyed_by.clone())
            .unwrap_or_default()
    };
    assert_eq!(keys("deployment", "changes"), ["does"]);
    assert_eq!(keys("route", "then"), ["from", "to"]);
    assert_eq!(keys("route", "chooses-by"), ["scorer"]);
    assert_eq!(keys("route", "rounds"), ["work"]);
    let shape = s
        .group("package")
        .and_then(|g| g.fields.iter().find(|f| f.name == "shape"))
        .unwrap();
    assert!(shape.partial);
}
