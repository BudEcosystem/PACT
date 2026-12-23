//! **How long the previous revision is kept** (docs/102 §8.4: "`keeps-previous-for`
//! defaults to at least the gate's detection horizon (the `holds-if` window
//! plus the slowest online signal), and the mirror keeps the artefacts that
//! long").
//!
//! # The detection horizon
//!
//! The horizon is how long after the last shift a regression the holds watch
//! for can still come to light:
//!
//! - the **longest `holds-if.over`** — how long the last step of the ramp
//!   watches its conditions (a step advances only once each condition's
//!   window has passed, [`super::holds`]), plus
//! - the **longest window of a metric sample a hold reads** — the slowest
//!   online signal: each observed sample (`metrics[]` of the observed state)
//!   of a hold condition's name, statistic and quantile, on any revision,
//!   whatever window it was read over. A regression shows in such a sample
//!   only once its window has filled.
//!
//! Before anything runs (the checker), no sample is known, and the horizon
//! is its first term alone: the least `keeps-previous-for` may be
//! (`serving/a-previous-revision-kept-shorter-than-its-detection`, in the
//! loader's `serving/revision.rs`).
//!
//! **No `holds-if`, no default.** A revision that holds its change to
//! nothing has nothing to detect, so nothing defines how long to wait for
//! it: `keeps-previous-for` is what is written, else nothing is kept (the
//! retire waits for sessions only, and the mirror keeps a retired
//! revision's artefacts not a moment past its retirement).
//!
//! # The retire waits
//!
//! The retire of the previous revision waits `keeps-previous-for` after the
//! last shift. The ramp's last step has already watched it for the longest
//! `holds-if.over` (its time floor), so the retire op carries the rest,
//! `keep-previous(<length>)`, and [`super::holds`] holds it that long
//! before the sessions policy is read. A plan with no shift left to run (the
//! target already takes all of the traffic) waits the whole of it.

use std::time::Duration;

use super::HoldCondition;
use super::plan::Settings;
use crate::observed::MetricSample;

/// The check a retire op waits under: `keep-previous(<length>)`.
pub const KEEP_PREVIOUS: &str = "keep-previous";

fn longest_over(holds_if: &[HoldCondition]) -> Duration {
    holds_if
        .iter()
        .filter_map(|c| c.over.as_deref().and_then(crate::duration))
        .max()
        .unwrap_or(Duration::ZERO)
}

/// The longest window of an observed sample some condition of `holds_if`
/// reads (by name, statistic and quantile, on any revision).
fn slowest_signal(holds_if: &[HoldCondition], metrics: &[MetricSample]) -> Duration {
    metrics
        .iter()
        .filter(|m| holds_if.iter().any(|c| c.name == m.name && c.statistic == m.statistic && (c.at.is_none() || c.at == m.at)))
        .filter_map(|m| m.over.as_deref().and_then(crate::duration))
        .max()
        .unwrap_or(Duration::ZERO)
}

/// The gate's detection horizon: the longest `holds-if.over` plus the
/// longest window of a sample a hold reads; `None` with no `holds-if`
/// (nothing to detect).
pub fn detection_horizon(holds_if: &[HoldCondition], metrics: &[MetricSample]) -> Option<Duration> {
    if holds_if.is_empty() {
        return None;
    }
    Some(longest_over(holds_if) + slowest_signal(holds_if, metrics))
}

/// How long the previous revision is kept after the last shift: what
/// `revision.keeps-previous-for` says, else the detection horizon; `None`
/// when neither is known.
pub fn keeps_previous_for(s: &Settings, metrics: &[MetricSample]) -> Option<Duration> {
    match s.keeps_previous_for.as_deref().and_then(crate::duration) {
        Some(d) => Some(d),
        None => detection_horizon(&s.holds_if, metrics),
    }
}

/// What the retire of the previous revision still waits once the ramp's
/// last step is done: `keeps-previous-for` less that step's time floor
/// (the longest `holds-if.over`), when the plan shifts with its holds; all
/// of it when it does not. `None` when there is nothing left to wait.
pub fn after_last_shift(s: &Settings, metrics: &[MetricSample], shifts_with_holds: bool) -> Option<Duration> {
    let keep = keeps_previous_for(s, metrics)?;
    let watched = if shifts_with_holds { longest_over(&s.holds_if) } else { Duration::ZERO };
    let rest = keep.saturating_sub(watched);
    (!rest.is_zero()).then_some(rest)
}

/// A length of time in the words it is written in: `90m` as `90m`, `3600s`
/// as `1h`.
pub fn written(d: Duration) -> String {
    let s = d.as_secs();
    if s > 0 && s.is_multiple_of(3600) {
        format!("{}h", s / 3600)
    } else if s > 0 && s.is_multiple_of(60) {
        format!("{}m", s / 60)
    } else if d.subsec_millis() == 0 {
        format!("{s}s")
    } else {
        format!("{}ms", d.as_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::Comparator;

    fn cond(name: &str, statistic: &str, over: Option<&str>) -> HoldCondition {
        HoldCondition {
            name: name.into(),
            over: over.map(str::to_string),
            statistic: statistic.into(),
            at: None,
            comparator: Comparator::Kept,
        }
    }

    fn sample(name: &str, statistic: &str, over: &str) -> MetricSample {
        MetricSample {
            name: name.into(),
            statistic: statistic.into(),
            over: Some(over.into()),
            ..MetricSample::default()
        }
    }

    /// Mutation, measured: leaving out the slowest signal (the horizon the
    /// longest `over` alone) fails the second assertion; a default with no
    /// `holds-if` fails the third.
    #[test]
    fn the_horizon_is_the_longest_window_plus_the_slowest_signal() {
        let holds = vec![cond("error-rate", "share", Some("10m")), cond("first-reply-within", "percentile", None)];
        assert_eq!(detection_horizon(&holds, &[]), Some(Duration::from_secs(600)));
        let metrics = vec![sample("first-reply-within", "percentile", "30m"), sample("queue-depth", "mean", "2h")];
        assert_eq!(detection_horizon(&holds, &metrics), Some(Duration::from_secs(2400)), "a sample no hold reads is no signal");
        assert_eq!(detection_horizon(&[], &metrics), None, "nothing to detect, no default");
        assert_eq!(written(Duration::from_secs(5400)), "90m");
        assert_eq!(written(Duration::from_secs(3600)), "1h");
    }
}
