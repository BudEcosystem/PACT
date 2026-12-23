//! docs/101 test 20: a change with no cost is refused
//! (`serving/a-change-with-no-cost`). A change says what it costs each time
//! (`costs:` on the change), or the verb it names does (`costs:` on the
//! engine's verb token); with neither, the price of making it is unknown and
//! it cannot be weighed against not making it.
//!
//! The fixture `tests/trees/serving-agent` has both kinds: `drain` writes its
//! own `costs:` (the engine's `drain` has none), `adapters.load` and
//! `replace` write none and their verbs have them.
//!
//! Mutation, measured: making `costs:` optional — the rule's push in
//! `serving/verbs.rs` taken out — fails every `*_is_refused` test below;
//! reading the change's `costs:` and not the token's fails
//! `the_fixture_is_clean` (`adapters.load`, `replace`) and two more; reading
//! the token's and not the change's fails `the_fixture_is_clean` (`drain`).

mod serving_support;

use serving_support::*;

const RULE: &str = "serving/a-change-with-no-cost";
const DEPLOYMENT: &str = "deployments/assist/deployment.yaml";
const ENGINE: &str = "engines/agent-engine.yaml";

#[test]
fn the_fixture_is_clean() {
    assert_clean(&check(tree("serving-agent")));
}

#[test]
fn a_change_with_no_cost_whose_verb_has_none_is_refused() {
    let p = edited(
        "serving-agent",
        DEPLOYMENT,
        "    costs:\n      unit-idle-for: {value: 60s, provenance: {source: \"the drain-within above\"}}\n",
        "",
    );
    let o = check(&p);
    assert_refused(&o, RULE);
    assert_eq!(o.count(RULE), 1, "{}", o.stdout);
    assert!(o.stdout.contains("does: drain"), "{}", o.stdout);
    assert!(o.stdout.contains("deployment.yaml:39:"), "refused where the change is written:\n{}", o.stdout);
}

#[test]
fn a_change_whose_verb_loses_its_cost_is_refused() {
    let p = edited(
        "serving-agent",
        ENGINE,
        "    costs:\n      loads-within: {value: 2s, provenance: {source: \"the engine's manual, loading an adapter\"}}\n",
        "",
    );
    let o = check(&p);
    assert_refused(&o, RULE);
    assert!(o.stdout.contains("does: adapters.load"), "{}", o.stdout);
}

#[test]
fn a_worked_example_change_with_no_cost_anywhere_is_refused() {
    let p = edited_example(&[(
        "engines/listen-engine.yaml",
        "    costs:\n      unit-down-for: {value: 60s, provenance: {source: \"the engine's manual, restart time (illustrative)\"}}\n",
        "",
    )]);
    let o = check(&p);
    assert_refused(&o, RULE);
    assert_eq!(o.count(RULE), 1, "only the listen deployment's `replace`:\n{}", o.stdout);
    assert!(o.stdout.contains("deployment 'listen'"), "{}", o.stdout);
}
