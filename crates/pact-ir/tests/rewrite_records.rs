//! `pact_ir::rewrite::records`: every rewrite of a catalogue read, and a
//! record any rule refuses left out with its refusals (plan §4.3).

mod support;

use pact_ir::ir::Obligation;
use pact_ir::rewrite::{Compare, records};

/// The worked catalogue's two rewrites read as written.
///
/// Mutation, measured: reading `obligation` absent as `exact` fails the
/// decode-to-wide-ep assertion; reading `present: no` as `yes` fails the
/// conditions assertion.
#[test]
fn the_worked_rewrites_read_as_written() {
    let c = support::example();
    let (read, refused) = records(&c.catalogue());
    assert!(refused.is_empty(), "{refused:#?}");
    let names: Vec<&str> = read.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["capture-graphs", "decode-to-wide-ep"]);
    let (graphs, wide) = (&read[0], &read[1]);
    assert_eq!(graphs.obligation, Obligation::Exact);
    assert_eq!(wide.obligation, Obligation::Approximate);
    assert_eq!(wide.status, "released");
    assert_eq!(wide.binds.get("width").map(String::as_str), Some("fact.unit.devices-per-pod"));
    let compares: Vec<&Compare> = wide.applies_when.iter().map(|c| &c.compare).collect();
    assert_eq!(
        compares,
        [&Compare::MoreThan("fact:unit.devices-per-pod".into()), &Compare::Present(false), &Compare::Present(false), &Compare::MoreThan("128".into())]
    );
    assert_eq!(wide.applies_when[3].text(), "metric batch-size percentile p50 over 1h more-than 128");
    assert!(wide.fixtures.is_empty());
}

/// The fixture tree adds each record's fixtures and a research rewrite,
/// which is read (it is checked like any other).
///
/// Mutation, measured: dropping research records from `records` (rather
/// than from `enumerate`) fails the names assertion.
#[test]
fn the_fixture_tree_reads_its_fixtures_and_its_research_rewrite() {
    let c = support::checked(&support::overlay("serving-rewrites", &[]));
    let (read, refused) = records(&c.catalogue());
    assert!(refused.is_empty(), "{refused:#?}");
    let names: Vec<&str> = read.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["capture-graphs", "decode-to-wide-ep", "pin-experts"]);
    assert_eq!(read[1].fixtures, [("moe-narrow".to_string(), "moe-wide".to_string())]);
    assert_eq!(read[2].status, "research");
}

/// A record a rule refuses is left out; each of its errors is a refusal
/// under the rule `pact check` gives, and every other record still reads.
///
/// Mutation, measured: keeping a record whose check found errors fails the
/// names assertion.
#[test]
fn a_record_a_rule_refuses_is_left_out() {
    let ir_only = "description: x\nmatches: {node: flow.ask, kind: decode}\napplies-when:\n  - {fact: model.routed-experts, present: yes}\nproduces: {into: deployment, patch: {}}\n";
    let root = support::overlay("", &[("rewrites/nothing-to-roll-back.yaml", "", ir_only)]);
    let c = support::checked(&root);
    let (read, refused) = records(&c.catalogue());
    let names: Vec<&str> = read.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["capture-graphs", "decode-to-wide-ep"]);
    let rules: Vec<&str> = refused.iter().map(|r| r.rule).collect();
    assert_eq!(rules, ["serving/an-ir-only-rewrite"]);
    assert_eq!(refused[0].path.as_deref(), Some("rewrites.nothing-to-roll-back"));
}
