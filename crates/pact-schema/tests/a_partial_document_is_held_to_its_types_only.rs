//! **`partial: yes` — part of a document, completed elsewhere** (docs/102 §5.1).
//!
//! A package's `shape:` is a deployment with holes in it: the deployment that
//! uses the package writes the cluster, the models, the devices. So inside a
//! `partial: yes` value the schema holds what a line SAYS — its type, its
//! choices, its floor, whether the setting exists at all — and not what the
//! whole document must have: `required:`, the companions one line demands of
//! another, `names:` and `key-names:`. Those are held on every deployment that
//! uses the package, after the merge. It is the `base: yes` exemption (see
//! `a_base_may_leave_required_lines_unwritten.rs`), declared on a field
//! rather than on a kind.
//!
//! Mutation, measured: make the `Ty::Group` arm of `check_value` stop setting
//! `inner.partial` and `a_shape_may_leave_required_lines_and_names_open`
//! fails with `schema/missing-field` for `cluster`, `route` and the pools'
//! `engine`, `schema/no-such-name` for `runs`, and `schema/missing-companion`
//! for the `statistic` a promise needs.

use pact_diag::Diagnostics;
use pact_doc::parse_yaml;
use pact_schema::Schema;

fn shipped() -> Schema {
    let mut d = Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(include_str!("../../../spec/schema.yaml"), &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    s.hosting()
}

/// One package version, held against the shipped `package` group.
fn package(shape: &str) -> Diagnostics {
    let yaml = format!(
        "description: two pools\nroles: [front, back]\nshape:\n{}",
        shape.lines().map(|l| format!("  {l}\n")).collect::<String>()
    );
    let node = parse_yaml(&yaml, camino::Utf8Path::new("package.yaml")).expect("parses");
    let mut d = Diagnostics::new();
    d.add_source("package.yaml", yaml.clone());
    shipped().validate(&node, "package", &mut d);
    d
}

fn rules(d: &Diagnostics) -> Vec<&'static str> {
    d.items().iter().map(|x| x.rule).collect()
}

const SHAPE: &str = "\
work:
  read-input: {kind: read-input}
  write-output: {kind: write-output, hands-on-every: step}
pools:
  front: {can-run: [read-input], runs: [read-input]}
  back: {can-run: [write-output], runs: [write-output-somewhere-else]}
promises: {first-reply-within: 1s}
";

#[test]
fn a_shape_may_leave_required_lines_and_names_open() {
    // No `cluster:`, no `route:`, no pool `engine:`, a `runs:` naming a work
    // the shape does not have, and `first-reply-within` without the
    // `statistic` it needs: every one of them is the deployment's to complete.
    let d = package(SHAPE);
    assert!(d.is_empty(), "{}", d.render());
}

#[test]
fn a_misspelt_setting_inside_a_shape_is_still_refused() {
    let d = package(&SHAPE.replace("can-run: [read-input]", "can-runn: [read-input]"));
    assert_eq!(rules(&d), ["schema/unknown-field"], "{}", d.render());
}

#[test]
fn a_shape_is_still_held_to_its_types_choices_and_floors() {
    // A word that is not one of the cadences.
    let d = package(&SHAPE.replace("hands-on-every: step", "hands-on-every: sometimes"));
    assert_eq!(rules(&d), ["schema/wrong-type"], "{}", d.render());
    assert!(d.items()[0].message.contains("hands-on-every"), "{}", d.render());

    // A count under its floor.
    let d = package(&format!("{SHAPE}replicas: {{devices-at-most: 0}}\n"));
    assert_eq!(rules(&d), ["schema/below-the-floor"], "{}", d.render());

    // Something that is not a length of time where one belongs.
    let d = package(&SHAPE.replace("first-reply-within: 1s", "first-reply-within: soon"));
    assert_eq!(rules(&d), ["schema/wrong-type"], "{}", d.render());
}

#[test]
fn the_same_lines_as_a_whole_deployment_are_refused() {
    // POSITIVE CONTROL: the exemption is the attribute's, not the group's. A
    // package's `fixtures:` are whole deployments, and the same lines there
    // draw every refusal the shape was spared.
    let yaml = format!(
        "description: two pools\nroles: [front, back]\nshape: {{}}\nfixtures:\n  alone:\n{}",
        SHAPE.lines().map(|l| format!("    {l}\n")).collect::<String>()
    );
    let node = parse_yaml(&yaml, camino::Utf8Path::new("package.yaml")).expect("parses");
    let mut d = Diagnostics::new();
    shipped().validate(&node, "package", &mut d);
    let r = rules(&d);
    assert!(r.contains(&"schema/missing-field"), "{}", d.render());
    assert!(r.contains(&"schema/no-such-name"), "{}", d.render());
}
