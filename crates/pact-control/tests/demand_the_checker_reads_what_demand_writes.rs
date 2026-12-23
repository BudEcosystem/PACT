//! `pact check` reads the fields `pact demand` writes and the cache
//! comparison reads (`pact_loader::serving::demand`): a sticky route's
//! session cache that forgets before the p95 gap is reported (a warning, as
//! docs/101 §5.1 says: served cold, not broken); a tier's `reads-at` and
//! `writes-at` are rates of bytes; a keep token's `per-token` is an amount of
//! memory; `reuse.shared-prefix-tokens` is a spread of counts in order; a
//! round's `counted-in` is a quantity its work is sized by.
//!
//! The fixture is `tests/trees/serving-demand` laid over the worked
//! catalogue, which checks clean as it is.

mod support;

use support::*;

const DEPLOYMENT: &str = "deployments/chat-sessions/deployment.yaml";

/// `(severity, rule)` of every diagnostic of the overlay with `changes`.
fn told(changes: &[(&str, &str, &str)]) -> Vec<(String, String)> {
    let c = checked(&overlay("serving-demand", changes));
    c.diags
        .items()
        .iter()
        .filter(|d| d.severity != pact_diag::Severity::Note)
        .map(|d| (format!("{:?}", d.severity).to_lowercase(), d.rule.to_string()))
        .collect()
}

#[test]
fn the_fixture_checks_clean() {
    assert_eq!(told(&[]), Vec::<(String, String)>::new());
}

/// Mutation, measured: `cache_holds` reversed fails this (and
/// `the_fixture_checks_clean`); reporting it as an error fails it; dropping
/// the `sticks-by` condition fails it.
#[test]
fn a_session_cache_that_forgets_before_the_p95_gap_is_a_warning() {
    let cold = told(&[(DEPLOYMENT, "forgets: {by: lease, after: 60s}", "forgets: {by: lease, after: 30s}")]);
    assert_eq!(cold, [("warning".to_string(), "serving/a-cache-that-forgets-before-the-next-turn".to_string())]);

    let at_the_gap = told(&[(DEPLOYMENT, "forgets: {by: lease, after: 60s}", "forgets: {by: lease, after: 45s}")]);
    assert!(at_the_gap.is_empty(), "an entry that lasts exactly the p95 gap is found: {at_the_gap:?}");

    let not_sticky = told(&[
        (DEPLOYMENT, "forgets: {by: lease, after: 60s}", "forgets: {by: lease, after: 30s}"),
        (DEPLOYMENT, "  sticks-by: session\n", ""),
    ]);
    assert!(not_sticky.iter().all(|(_, r)| r != "serving/a-cache-that-forgets-before-the-next-turn"), "{not_sticky:?}");
}

/// Mutation, measured: accepting an amount with no `/s` fails this.
#[test]
fn a_tier_rate_is_bytes_per_second() {
    for bad in ["reads-at: fast", "reads-at: 25 GB"] {
        let t = told(&[(DEPLOYMENT, "reads-at: 25 GB/s", bad)]);
        assert_eq!(t, [("error".to_string(), "serving/a-rate-that-does-not-read".to_string())], "{bad}");
    }
    let t = told(&[(DEPLOYMENT, "writes-at: 12 GB/s", "writes-at: 12")]);
    assert_eq!(t, [("error".to_string(), "serving/a-rate-that-does-not-read".to_string())]);
}

/// Mutation, measured: not reading `per-token` fails this.
#[test]
fn a_keep_tokens_per_token_is_an_amount_of_memory() {
    let grows = "its own paged cache, which grows with the requests in flight (illustrative)\n    grows: yes";
    let t = told(&[("engines/token-engine-a.yaml", grows, &format!("{grows}\n    per-token: lots"))]);
    assert_eq!(t, [("error".to_string(), "loader/a-memory-figure-that-does-not-read".to_string())]);
    assert!(told(&[("engines/token-engine-a.yaml", grows, &format!("{grows}\n    per-token: 160 KiB"))]).is_empty());
}

/// Mutation, measured: skipping the order check fails this; so does
/// accepting a fraction of a token.
#[test]
fn reuse_is_a_spread_of_counts_in_order() {
    let reuse = "{at-least: 3380, typical: 3380, p95: 3380, at-most: 3380}";
    let t = told(&[(DEPLOYMENT, reuse, "{at-least: 3380, typical: 3380, p95: 3380, at-most: 3000}")]);
    assert_eq!(t, [("error".to_string(), "serving/a-distribution-out-of-order".to_string())]);
    let t = told(&[(DEPLOYMENT, reuse, "{at-least: 3380.5, typical: 3381}")]);
    assert_eq!(t, [("error".to_string(), "serving/a-quantity-that-does-not-read".to_string())]);
}

/// Mutation, measured: checking `counted-in` against the quantity list only
/// (not against what the work is sized by) fails this.
#[test]
fn a_round_is_counted_in_a_quantity_its_work_is_sized_by() {
    let admits = "  admits: {memory-under: 0.9}";
    let round = |q: &str| format!("  admits: {{memory-under: 0.9}}\n  rounds:\n    - {{work: write-answer, at-most: 2, counted-in: {q}}}");
    for (q, expect) in [("tokens", true), ("images", true), ("text-tokens", false)] {
        let r = round(q);
        let t = told(&[(DEPLOYMENT, admits, r.as_str())]);
        if expect {
            assert_eq!(t, [("error".to_string(), "serving/a-quantity-that-does-not-read".to_string())], "{q}");
        } else {
            assert!(t.is_empty(), "{q}: {t:?}");
        }
    }
}
