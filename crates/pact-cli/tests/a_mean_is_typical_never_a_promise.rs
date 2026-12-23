//! Doc 101 test 27 (docs/101 §4.11l): a promise written over the mean loads
//! only with `measured-at: typical` — a mean is the typical value, and can
//! never back a promise a caller reads as "always".
//!
//! Mutation, measured: accepting `statistic: mean` with `measured-at:
//! worst-case` (the check reading only an absent `measured-at`) fails
//! `a_mean_measured_at_the_worst_case_is_refused`.

mod serving_support;

use serving_support::*;

const FILE: &str = "deployments/chat-a/deployment.yaml";
const P95: &str = "  statistic: p95\n";

fn with(statistic: &str) -> Outcome {
    check_with(&["--deny-warnings"], edited_example(&[(FILE, P95, statistic)]))
}

#[test]
fn a_mean_measured_at_the_worst_case_is_refused() {
    assert_refused(&with("  statistic: mean\n  measured-at: worst-case\n"), "serving/a-mean-promised-as-worst-case");
}

#[test]
fn a_mean_that_does_not_say_where_it_was_measured_is_refused() {
    assert_refused(&with("  statistic: mean\n"), "serving/a-mean-promised-as-worst-case");
}

#[test]
fn a_mean_measured_at_the_typical_load_loads() {
    assert_clean(&with("  statistic: mean\n  measured-at: typical\n"));
}

#[test]
fn a_percentile_promises_the_worst_case() {
    assert_clean(&with("  statistic: p95\n  measured-at: worst-case\n"));
}
