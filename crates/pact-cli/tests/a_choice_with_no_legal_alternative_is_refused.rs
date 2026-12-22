//! **A choice with no legal alternative is refused** (docs/102 §7.3
//! "Alternatives", §7.6 `decided`; plan §4.1, §5; slice S1).
//!
//! A `decided.<path>` that writes `instead-of` is a choice node at the node
//! holding `<path>`: the value chosen first (`chosen: 0`), then each value
//! set aside. An alternative is legal when it names something that exists
//! and checks — a package version the catalogue has, not research; a value
//! of the field's type. `tests/trees/serving-ir`:
//!
//! - `ir-uses` chose pd-split@2 over aggregated@1: both legal, no refusal;
//! - `ir-research` chose a research package over two that do not exist:
//!   nothing it could be built from, refused
//!   (`ir/a-choice-with-no-legal-alternative`), by `pact ir` (exit 1) and
//!   not by `pact check` (the catalogue is clean);
//! - with only nonexistent alternatives but a legal chosen value, the choice
//!   stands and each alternative says why it is not legal.
//!
//! Mutations, measured:
//! - `build/choices.rs` not reading a package's `status:` (research counted
//!   legal): the `ir-research` refusal is not said;
//! - `invariants/structure.rs` refusing a choice when any alternative is not
//!   legal (`all` for `any`): the hand-built one-legal case and `ir-uses`
//!   set against a nonexistent version are refused, failing two tests;
//! - `build/choices.rs` taking any value as a whole number: the `parallel`
//!   assertion fails.

mod pact_ir_support;
mod serving_support;

use pact_ir::invariants::structure;
use pact_ir::ir::{A_CHOICE_WITH_NO_LEGAL_ALTERNATIVE, Alternative, Choice, Level};
use pact_ir::testing::IrBuilder;
use serving_support::{assert_clean, check_with, copy_tree, fresh, ir};

#[test]
fn a_choice_of_packages_says_what_was_weighed() {
    let root = pact_ir_support::ir_tree(fresh, copy_tree);
    assert_clean(&check_with(&["--deny-warnings"], &root));
    let c = pact_ir_support::checked(&root);
    let b = pact_ir_support::one(&c, "ir-uses");
    assert!(b.ir.refusals.is_empty(), "{:#?}", b.ir.refusals);
    let choice = b.ir.choice("ir-uses#decision/uses").expect("a choice at decided.uses");
    assert_eq!(choice.decided.as_deref(), Some("decided.uses"));
    assert_eq!(choice.chosen, Some(0));
    let values: Vec<(&str, bool)> = choice.alternatives.iter().map(|a| (a.value.as_str(), a.legal)).collect();
    assert_eq!(values, vec![("pd-split@2", true), ("aggregated@1", true)]);
    assert!(choice.alternatives[1].why.as_deref().is_some_and(|w| w.contains("long prompts")), "a legal one says why it lost");
    assert!(b.ir.node(&choice.at).is_some(), "the choice is at a node of the IR");
}

#[test]
fn a_research_choice_set_against_nothing_is_refused() {
    let root = pact_ir_support::ir_tree(fresh, copy_tree);
    let run = ir(root.join("deployments/ir-research"), &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.count(A_CHOICE_WITH_NO_LEGAL_ALTERNATIVE), 1, "{}", run.stderr);
    assert!(run.stderr.contains("is research"), "{}", run.stderr);
    assert!(run.stderr.contains("no package 'gone' at version 3"), "{}", run.stderr);

    // Set against nothing that exists, a legal choice stands.
    let dir = pact_ir_support::ir_tree(fresh, copy_tree);
    let file = dir.join("deployments/ir-uses/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("value: \"aggregated@1\"", "value: \"aggregated@7\"", 1)).unwrap();
    let c = pact_ir_support::checked(&dir);
    let b = pact_ir_support::one(&c, "ir-uses");
    assert!(b.ir.refusals.is_empty(), "{:#?}", b.ir.refusals);
    let alt = &b.ir.choice("ir-uses#decision/uses").unwrap().alternatives[1];
    assert!(!alt.legal);
    assert_eq!(alt.why.as_deref(), Some("the catalogue has no package 'aggregated' at version 7"));
}

#[test]
fn a_value_of_another_type_is_not_legal() {
    // The layout weighed in tests/trees/serving-laws (laid over a copy of
    // the worked catalogue): two values of the field's type, and one that is
    // not.
    let dir = fresh("ir-laws");
    copy_tree(&serving_support::example(), &dir);
    copy_tree(&serving_support::tree("serving-laws"), &dir);
    let file = dir.join("deployments/chat-laws/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replacen("- {value: \"1\", because:", "- {value: \"lots\", because:", 1)).unwrap();
    let c = pact_ir_support::checked(&dir);
    let b = pact_ir_support::one(&c, "chat-laws");
    let choice = b.ir.choices.iter().find(|c| c.decided.as_deref() == Some("decided.pools.writers.unit.parallel.tp")).expect("the layout choice");
    let legal: Vec<(&str, bool)> = choice.alternatives.iter().map(|a| (a.value.as_str(), a.legal)).collect();
    assert_eq!(legal[1], ("4", true));
    assert_eq!(legal[2], ("lots", false), "parallel: a whole number");
    assert_eq!(b.ir.node(&choice.at).map(|n| n.level), Some(Level::L4), "at the unit");
}

#[test]
fn any_choice_with_no_legal_alternative_is_refused_whoever_made_it() {
    let alt = |index: usize, legal: bool| Alternative { index, value: format!("v{index}"), lowering: None, legal, why: (!legal).then(|| "gone".into()) };
    let choice = |alts: Vec<Alternative>| Choice { id: "d#decision/x".into(), level: Level::L3, at: "d#work/w".into(), decided: Some("decided.x".into()), alternatives: alts, chosen: Some(0) };
    let base = || IrBuilder::new("d").node("d#work/w", Level::L3, "flow.ask").attr("d#work/w", pact_ir::invariants::structure::LEAF_ATTR, serde_json::json!("a work no pool runs"));
    let none = base().choice_with(choice(vec![alt(0, false), alt(1, false)])).build();
    let said = structure::check(&none);
    assert_eq!(said.iter().filter(|r| r.rule == A_CHOICE_WITH_NO_LEGAL_ALTERNATIVE).count(), 1);
    assert_eq!(said[0].path.as_deref(), Some("decided.x"));
    let one = base().choice_with(choice(vec![alt(0, false), alt(1, true)])).build();
    assert!(structure::check(&one).is_empty());
    let empty = base().choice_with(choice(vec![])).build();
    assert_eq!(structure::check(&empty).len(), 1, "a choice of nothing has no legal alternative");
}
