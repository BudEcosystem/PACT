//! **`unrendered-allowed:` and `absent-means:` mean something, or the
//! specification does not load** (docs/102 §6.3).
//!
//! `unrendered-allowed: never` is what keeps a backend default from deciding a
//! failure policy, a tenancy boundary or an answer class. Two ways it could
//! load and do nothing: a misspelt word (`nevr`) that reads as the default
//! `best-effort`, and a `never` field that may be left out and says nothing of
//! what leaving it out means — so a renderer has nothing of PACT's own to
//! write, and the target's default decides after all.
//!
//! Mutations, measured: delete the call to
//! `check_render_attributes_say_something` in `Schema::from_node` and
//! `a_word_that_is_not_one_of_the_two_is_refused` and
//! `a_never_field_that_may_be_left_out_says_what_that_means` fail, each
//! loading with no error; stop reading `absent-means:` in `from_doc` and
//! `the_two_attributes_are_read_off_the_specification` fails, and the shipped
//! specification no longer loads.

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

fn field<'a>(s: &'a Schema, group: &str, name: &str) -> &'a pact_schema::Field {
    s.group(group)
        .and_then(|g| g.fields.iter().find(|f| f.name == name))
        .unwrap_or_else(|| panic!("{group}.{name}"))
}

#[test]
fn the_two_attributes_are_read_off_the_specification() {
    let (s, d) = load(
        "groups:\n  hand-off:\n    fields:\n      on-failure:\n        type: one-of\n        choices: [fail, recompute]\n        unrendered-allowed: never\n        absent-means: fail\n      packed-as:\n        type: text\n        unrendered-allowed: best-effort\n      every:\n        type: text\n",
    );
    assert!(d.is_empty(), "{}", d.render());
    let on_failure = field(&s, "hand-off", "on-failure");
    assert_eq!(on_failure.unrendered_allowed.as_deref(), Some("never"));
    assert_eq!(on_failure.absent_means.as_deref(), Some("fail"));
    assert_eq!(field(&s, "hand-off", "packed-as").unrendered_allowed.as_deref(), Some("best-effort"));
    // Nothing written is nothing read: inheritance is the reader's, not the
    // schema's (`pact_loader::serving::resolved::fields`).
    assert_eq!(field(&s, "hand-off", "every").unrendered_allowed, None);
}

#[test]
fn a_word_that_is_not_one_of_the_two_is_refused() {
    let (_, d) = load("groups:\n  pool:\n    fields:\n      runs:\n        type: text\n        unrendered-allowed: nevr\n");
    assert_eq!(rules(&d), ["schema/no-such-render-allowance"], "{}", d.render());
    assert!(d.items()[0].message.contains("'pool.runs'"));
    assert!(d.items()[0].message.contains("never and best-effort"));
    assert!(d.items()[0].fix.contains("problem with the specification itself"));
}

#[test]
fn a_never_field_that_may_be_left_out_says_what_that_means() {
    let (_, d) = load("groups:\n  route:\n    fields:\n      when-the-picker-is-down:\n        type: text\n        unrendered-allowed: never\n");
    assert_eq!(rules(&d), ["schema/a-never-field-that-says-nothing-when-absent"], "{}", d.render());
    assert!(d.items()[0].message.contains("'route.when-the-picker-is-down'"));
}

#[test]
fn a_required_never_field_and_a_never_group_owe_no_absent_meaning() {
    let (_, d) = load(
        "groups:\n  pool:\n    fields:\n      engine:\n        type: text\n        required: yes\n        unrendered-allowed: never\n      precision:\n        type: group:prec\n        unrendered-allowed: never\n  prec:\n    fields:\n      kv: {type: text}\n",
    );
    assert!(d.is_empty(), "{}", d.render());
}

#[test]
fn the_shipped_specification_marks_its_never_fields_and_says_what_each_absence_means() {
    let mut d = Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(include_str!("../../../spec/schema.yaml"), &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    for (group, name, absent) in [
        ("work", "answers", Some("derived")),
        ("work", "kind", None),
        ("pool", "engine", None),
        ("hand-off", "on-failure", Some("fail")),
        ("route", "when-the-picker-is-down", Some("refuse")),
        ("kept", "kept-apart-by", Some("tenant")),
        ("change", "in-flight", Some("drain")),
    ] {
        let f = field(&s, group, name);
        assert_eq!(f.unrendered_allowed.as_deref(), Some("never"), "{group}.{name}");
        assert_eq!(f.absent_means.as_deref(), absent, "{group}.{name}");
    }
    assert_eq!(field(&s, "pool", "memory").unrendered_allowed, None);
}
