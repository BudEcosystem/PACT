//! A fork whose width is the answer of one of its own `let`s, asked only
//! after a warm-up of the requests it starts, waits for requests it has not
//! started (docs/102 §5.4 (10), §12 price 4; plan of phases 5-6 §5, "an
//! allocator width that needs warm-up"): `serving/a-width-that-waits-for-its-own-fork`.
//!
//! Fixture: `tests/trees/serving-pushdown`'s `width-allocator`, whose width is
//! `let:w` asked before the fork (`warmup: "0"`): clean as it is.
//!
//! Mutation, measured: never firing the rule (its warm-up test made
//! `false`) fails `a_width_that_waits_for_a_warmup_of_its_own_fork_is_refused`.
//! Its converse — refusing every `let:` width — would fail
//! `a_width_asked_before_the_fork_is_admitted` (by its assertion, not run).

mod serving_support;

use serving_support::*;

const WIDTH: &str = "deployments/width-allocator/deployment.yaml";

#[test]
fn a_width_asked_before_the_fork_is_admitted() {
    assert_clean(&check_with(&["--deny-warnings"], tree("serving-pushdown")));
}

#[test]
fn a_width_that_waits_for_a_warmup_of_its_own_fork_is_refused() {
    for warmup in ["2", "settings.batch.max-running"] {
        let path = edited("serving-pushdown", WIDTH, "warmup: \"0\", shares", &format!("warmup: \"{warmup}\", shares"));
        let out = check(&path);
        assert_refused(&out, "serving/a-width-that-waits-for-its-own-fork");
        assert_eq!(out.count("serving/a-width-that-waits-for-its-own-fork"), 1, "{warmup}: {}", out.stdout);
        assert!(out.stdout.contains("let:w"), "{}", out.stdout);
    }
}

#[test]
fn a_width_with_no_warmup_written_is_asked_before_the_fork() {
    let path = edited("serving-pushdown", WIDTH, "warmup: \"0\", ", "");
    assert_clean(&check_with(&["--deny-warnings"], &path));
}
