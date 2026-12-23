//! docs/101 §4.11g: an adapter is a model row of its own whose `adapter-of:`
//! names the model it adapts, and a pool loads it on top of that model and
//! nowhere else (`serving/an-adapter-of-another-model`). The fixture
//! `tests/trees/serving-agent` loads two adapters of `base-model-a` on the
//! pool that loads `base-model-a`.
//!
//! Mutation, measured: holding `adapter-of` to any row of the catalogue
//! (not the pool's `models`) fails `an_adapter_of_another_model_is_refused`;
//! taking a row with no `adapter-of` as fine fails
//! `a_model_served_whole_is_not_an_adapter`.

mod serving_support;

use serving_support::*;

const RULE: &str = "serving/an-adapter-of-another-model";
const DEPLOYMENT: &str = "deployments/assist/deployment.yaml";

#[test]
fn the_fixture_is_clean() {
    assert_clean(&check(tree("serving-agent")));
}

#[test]
fn an_adapter_of_another_model_is_refused() {
    let o = check(edited("serving-agent", DEPLOYMENT, "{model: adapter-terms}", "{model: adapter-of-b}"));
    assert_refused(&o, RULE);
    assert_eq!(o.count(RULE), 1, "{}", o.stdout);
    assert!(o.stdout.contains("adapts 'other-model-b'") && o.stdout.contains("'base-model-a'"), "{}", o.stdout);
}

#[test]
fn a_model_served_whole_is_not_an_adapter() {
    let o = check(edited("serving-agent", DEPLOYMENT, "{model: adapter-terms}", "{model: other-model-b}"));
    assert_refused(&o, RULE);
    assert!(o.stdout.contains("has no `adapter-of:`"), "{}", o.stdout);
}

#[test]
fn an_adapter_of_a_model_the_pool_loads_is_fine_whichever_row() {
    let p = edited_all(
        "serving-agent",
        &[
            ("catalog.yaml", "  adapter-of-b:\n    description: An adapter made for other-model-b.\n    adapter-of: other-model-b\n", "  adapter-of-b:\n    description: An adapter made for base-model-a after all.\n    adapter-of: base-model-a\n"),
            (DEPLOYMENT, "{model: adapter-terms}", "{model: adapter-of-b}"),
            // `adapter-terms` is loaded nowhere now, so its row says so.
            ("catalog.yaml", "    adapter-of: base-model-a\n    served-by:\n      - runtime: agent-engine\n        deployment: assist\n  other-model-b:", "    adapter-of: base-model-a\n  other-model-b:"),
        ],
    );
    assert_clean(&check(p));
}

/// docs/101 §4.11g: an adapter row is served by its base model's deployment,
/// so its `served-by:` names the deployment that loads it as an adapter
/// (`adapters.loaded.<a>.model`), and is held to that deployment as a row
/// served whole is: a deployment that does not load it does not bear it out.
///
/// Mutation, measured: `served_by` in `rows.rs` reading only a pool's
/// `models:` refuses the fixture's two adapter rows and fails the first
/// assertion; reading any adapter of the deployment as loading every row
/// fails the second.
#[test]
fn an_adapter_row_is_served_by_the_deployment_that_loads_it() {
    const BORNE_OUT: &str = "serving/a-served-by-line-its-deployment-does-not-bear-out";
    assert_eq!(check(tree("serving-agent")).count(BORNE_OUT), 0);
    let o = check(edited("serving-agent", DEPLOYMENT, "        billing-terms: {model: adapter-terms}\n", ""));
    assert_refused(&o, BORNE_OUT);
    assert_eq!(o.count(BORNE_OUT), 1, "{}", o.stdout);
    assert!(o.stdout.contains("'adapter-terms'"), "{}", o.stdout);
}
