//! A route holds no expression (docs/101 §10 price 4; docs/102 §6.8, §12
//! price 4; plan of phases 5-6 D6): a fork's `width` and `warmup`, a
//! `let`'s name, and a stop rule's `setting` and `value` are numbers or
//! names, and `let:<name>` is a name for an operator pool's answer, never
//! arithmetic on it: `serving/an-expression-in-a-route-value`. A name that
//! names nothing is `serving/a-route-value-that-names-nothing`.
//!
//! Fixture: `tests/trees/serving-pushdown`, clean as it is.
//!
//! Mutation, measured: `pact_loader::serving::pushdown::slot` reading
//! `let:` and anything after it as a `let` fails
//! `arithmetic_on_a_let_is_refused` (and `let:s / 2` in
//! `an_expression_in_a_width_or_a_warmup_is_refused`).

mod serving_support;

use serving_support::*;

const CONFIDENCE: &str = "deployments/confidence-threshold/deployment.yaml";
const PACKAGE: &str = "packages/confidence-vote/1/package.yaml";
const WIDTH: &str = "deployments/width-allocator/deployment.yaml";

fn refused_as(path: &str, rule: &str) {
    let out = check(repinned(path));
    assert_refused(&out, rule);
}

#[test]
fn arithmetic_on_a_let_is_refused() {
    let path = edited("serving-pushdown", PACKAGE, "value: \"let:s\"", "value: \"let:s*2\"");
    refused_as(&path, "serving/an-expression-in-a-route-value");
}

#[test]
fn an_expression_in_a_literal_stop_value_is_refused() {
    let path = edited("serving-pushdown", PACKAGE, "value: \"let:s\"", "value: \"0.5*2\"");
    refused_as(&path, "serving/an-expression-in-a-route-value");
}

#[test]
fn an_expression_in_a_width_or_a_warmup_is_refused() {
    for (from, to) in [("width: \"8\"", "width: \"3+1\""), ("warmup: \"2\"", "warmup: \"(2)\""), ("width: \"8\"", "width: \"let:s / 2\"")] {
        let path = edited("serving-pushdown", CONFIDENCE, from, to);
        let out = check(&path);
        assert_refused(&out, "serving/an-expression-in-a-route-value");
    }
}

#[test]
fn a_let_name_for_no_let_is_refused() {
    let path = edited("serving-pushdown", PACKAGE, "value: \"let:s\"", "value: \"let:t\"");
    refused_as(&path, "serving/a-route-value-that-names-nothing");
    let path = edited("serving-pushdown", CONFIDENCE, "width: \"8\"", "width: \"wide\"");
    assert_refused(&check(&path), "serving/a-route-value-that-names-nothing");
}

#[test]
fn a_literal_stop_value_and_a_setting_width_are_admitted() {
    let path = edited("serving-pushdown", PACKAGE, "value: \"let:s\"", "value: \"0.4\"");
    assert_clean(&check_with(&["--deny-warnings"], repinned(&path)));
    // A package fills its width with a count; a deployment of its own may
    // name a setting of the forked pool.
    let path = edited("serving-pushdown", WIDTH, "width: \"let:w\"", "width: \"settings.batch.max-running\"");
    assert_clean(&check_with(&["--deny-warnings"], &path));
}
