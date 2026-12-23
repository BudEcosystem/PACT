//! Where ceilings trip, on both forms (S6).
//!
//! A ceiling is counted in the meter `spec/serving-ir.yaml` `ceilings:`
//! gives its word, summed step by step: `tokens` (in and out), `cost`,
//! `attempts` (each step is one), `tool-calls`, `time` (seconds). A ceiling
//! written `…-at-most` trips at the first step whose running sum is above
//! it; one written `…-under` at the first step whose running sum reaches it.
//!
//! **Unlowered**, the agent runs its loop itself: each attempt is a step,
//! then the settle step when there is one. **Lowered**, a deployment serves
//! the loop as one forked request: each attempt's usage reaches the run
//! record only through a meter the lowering maps the ceiling to
//! (`Lowering::meters`) **and** the walker reports for every attempt
//! ([`pact_control::walker::ForkPlan::per_attempt`]); a ceiling with no such
//! meter never trips on the served form, which is what V15 refuses.

use pact_control::walker::WalkPlan;

use super::{AttemptUsage, Ceiling, Trip};
use crate::ir::Lowering;

/// The quantity one step adds to `meter`; `None` when the step does not
/// say (no cost known, no time measured).
pub(super) fn quantity(meter: &str, u: &AttemptUsage) -> Option<f64> {
    match meter {
        "tokens" => Some((u.tokens_in + u.tokens_out) as f64),
        "cost" => u.cost,
        "attempts" => Some(1.0),
        "tool-calls" => Some(u.tool_calls as f64),
        "time" => u.seconds,
        _ => None,
    }
}

/// A ceiling's value as a number in its meter's unit: a count, money
/// (`0.01 USD`, the amount), or a duration (`30s`, `2m`, `1h`, `500ms`) in
/// seconds. `None` when it does not read.
pub(super) fn limit(value: &str) -> Option<f64> {
    let first = value.split_whitespace().next()?;
    if let Ok(n) = first.parse::<f64>() {
        return Some(n);
    }
    let (digits, unit) = first.split_at(first.find(|c: char| !(c.is_ascii_digit() || c == '.'))?);
    let n: f64 = digits.parse().ok()?;
    let per = match unit {
        "ms" => 0.001,
        "s" => 1.0,
        "m" => 60.0,
        "h" => 3600.0,
        _ => return None,
    };
    Some(n * per)
}

/// Whether a running sum `sum` has gone past a ceiling of word `word`.
fn past(word: &str, sum: f64, limit: f64) -> bool {
    if word.ends_with("-under") { sum >= limit } else { sum > limit }
}

/// The first step of `steps` at which `ceiling`, counted in `meter`, trips.
fn trip(ceiling: &Ceiling, meter: Option<&str>, steps: &[&AttemptUsage]) -> Trip {
    let at_attempt = (|| {
        let meter = meter?;
        let limit = limit(&ceiling.value)?;
        let mut sum = 0.0;
        for (i, u) in steps.iter().enumerate() {
            sum += quantity(meter, u)?;
            if past(&ceiling.word, sum, limit) {
                return Some(i);
            }
        }
        None
    })();
    Trip {
        ceiling: ceiling.word.clone(),
        at_attempt,
    }
}

pub(super) fn unlowered(ceilings: &[Ceiling], usage: &[AttemptUsage], settle: Option<&AttemptUsage>) -> Vec<Trip> {
    let meters = crate::ir::ceilings();
    let steps: Vec<&AttemptUsage> = usage.iter().chain(settle).collect();
    let mut out: Vec<Trip> = ceilings.iter().map(|c| trip(c, meters.get(&c.word).map(String::as_str), &steps)).collect();
    out.sort();
    out
}

pub(super) fn lowered(ceilings: &[Ceiling], lowering: &Lowering, walk: &WalkPlan, usage: &[AttemptUsage]) -> Vec<Trip> {
    let reported = super::per_attempt(walk);
    let steps: Vec<&AttemptUsage> = usage.iter().collect();
    let mut out: Vec<Trip> = ceilings
        .iter()
        .map(|c| {
            let meter = lowering.meters.get(&c.word).map(String::as_str).filter(|m| reported.iter().any(|r| r == m));
            trip(c, meter, &steps)
        })
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading `…-under` as `…-at-most` (strictly
    /// above) fails the cost line; dropping the unit table fails `2m`.
    #[test]
    fn a_ceiling_reads_in_its_unit_and_trips_past_it() {
        assert_eq!(limit("6000"), Some(6000.0));
        assert_eq!(limit("0.01 USD"), Some(0.01));
        assert_eq!(limit("2m"), Some(120.0));
        assert_eq!(limit("500ms"), Some(0.5));
        assert!(past("cost-per-request-under", 0.01, 0.01));
        assert!(!past("tokens-at-most", 6000.0, 6000.0));
    }
}
