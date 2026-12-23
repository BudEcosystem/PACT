//! **`host-only: yes` — a line only a host's catalogue may hold** (docs/101 §2).
//!
//! `served-by.deployment` and the catalogue's `deployments:`, `engines:`,
//! `clusters:` and the rest say how one host serves a model. In a workspace
//! they would tie an agent's tree to a machine, so the schema refuses them
//! there with `schema/a-machine-in-the-tree`, at the key the author typed, and
//! reads nothing under it. [`Schema::hosting`] is the one mode in which they
//! are ordinary fields.
//!
//! Mutation, measured: drop the `f.host_only && !self.hosting` arm in
//! `Schema::check_group` and every refusal test here fails; the nested one
//! reports `schema/unknown-field` for the misspelt line it should never have
//! read.

use pact_diag::Diagnostics;
use pact_doc::parse_yaml;
use pact_schema::Schema;

const MACHINE: &str = "schema/a-machine-in-the-tree";

fn spec_from(text: &str) -> Schema {
    let mut d = Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    s
}

fn shipped() -> Schema {
    spec_from(include_str!("../../../spec/schema.yaml"))
}

const SMALL: &str = "\
groups:
  shelf:
    fields:
      label: {type: text}
      machine:
        type: group:machine
        host-only: yes
  machine:
    fields:
      name: {type: text, required: yes}
";

fn validate(schema: &Schema, group: &str, yaml: &str) -> Diagnostics {
    let node = parse_yaml(yaml, camino::Utf8Path::new("doc.yaml")).expect("parses");
    let mut d = Diagnostics::new();
    d.add_source("doc.yaml", yaml);
    schema.validate(&node, group, &mut d);
    d
}

fn rules(d: &Diagnostics) -> Vec<&'static str> {
    d.items().iter().map(|x| x.rule).collect()
}

#[test]
fn a_host_only_line_is_refused_at_its_key_and_nothing_under_it_is_read() {
    // `nmae:` is misspelt and `name:` is missing: two mistakes the schema would
    // report anywhere else. Under a refused line, neither is said.
    let d = validate(&spec_from(SMALL), "shelf", "label: a\nmachine:\n  nmae: box\n");
    assert_eq!(rules(&d), [MACHINE], "{}", d.render());
    let refusal = &d.items()[0];
    assert_eq!(refusal.span.line, 2, "the caret is on the key the author typed");
    assert!(refusal.message.contains("'machine'"));
    assert!(refusal.message.contains("a workspace never names a machine"));
    assert!(refusal.fix.contains("catalog.yaml"));
}

#[test]
fn the_same_line_is_an_ordinary_field_when_hosting() {
    let schema = spec_from(SMALL).hosting();
    assert!(validate(&schema, "shelf", "machine:\n  name: box\n").is_empty());
    // ...and is held to its types like any other once it may be written.
    let d = validate(&schema, "shelf", "machine:\n  nmae: box\n");
    assert!(rules(&d).contains(&"schema/unknown-field"), "{}", d.render());
    assert!(!rules(&d).contains(&MACHINE));
}

#[test]
fn a_line_that_is_not_written_is_not_refused() {
    assert!(validate(&spec_from(SMALL), "shelf", "label: a\n").is_empty());
}

#[test]
fn a_deployment_on_a_workspace_row_is_refused_by_the_shipped_specification() {
    let d = validate(
        &shipped(),
        "catalog",
        "version: 1\nmodels:\n  m:\n    served-by:\n      - runtime: r\n        deployment: chat\n",
    );
    assert_eq!(rules(&d), [MACHINE], "{}", d.render());
}

#[test]
fn every_serving_collection_of_the_shipped_catalogue_is_host_only() {
    let schema = shipped();
    let catalog = schema.group("catalog").expect("catalog");
    let host_only: Vec<&str> = catalog
        .fields
        .iter()
        .filter(|f| f.host_only)
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(
        host_only,
        [
            "deployments",
            "engines",
            "clusters",
            "packages",
            "records",
            "rewrites",
            "measurements",
            // Phases 3-4: the eval gate's host records (docs/102 §6.11).
            "bindings",
            "verdicts"
        ]
    );
    let served_by = schema.group("served-by").expect("served-by");
    assert!(served_by.fields.iter().any(|f| f.name == "deployment" && f.host_only));
    // A workspace's own fields are never host-only: the attribute marks the
    // host's half and nothing else.
    let workspace = schema.group("workspace").expect("workspace");
    assert!(workspace.fields.iter().all(|f| !f.host_only));
}
