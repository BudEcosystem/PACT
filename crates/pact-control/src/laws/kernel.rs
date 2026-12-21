//! **The law kernel** (docs/102 §4.6, §6.1 C9): the four laws the
//! controller executes, each a pure function from a value, the signal it
//! follows and the line that signal is held to, to the next value — and
//! every next value clamped to the revision's bounds, never outside them.
//!
//! | Law | Next value |
//! |---|---|
//! | `at-least-quantile` | keeps the named metric's quantile under its line: grows in proportion as soon as the quantile is over the line; shrinks by one step only when the quantile, spread over one step fewer, would still be under it |
//! | `target-track` | proportional to the signal over its target, ⌈value × signal ÷ target⌉, holding inside a band of [`TOLERANCE`] either side of the target |
//! | `step-bounded` | one step toward the line: up a step when the signal is over it, down a step when under, nothing when on it |
//! | `follow-ratio` | the ratio it held to the pool it follows, carried to that pool's next value: ⌈value × partner's next ÷ partner's now⌉ |
//!
//! A signal over its line means more is needed (more members, a larger
//! value); every law reads it that way. The words are `spec/kernel.yaml`
//! `kernels.laws` and the schema's `decision.law`, held equal by
//! [`super::Law::WORDS`]'s test.

use super::Law;

/// The band either side of a target inside which `target-track` holds:
/// a tenth.
pub const TOLERANCE: f64 = 0.1;

/// What one law reads: the value now, the signal (`None` when not known),
/// the line it is held to, the step `step-bounded` and a careful
/// `at-least-quantile` shrink move by, and the bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub now: f64,
    pub signal: Option<f64>,
    pub line: Option<f64>,
    /// The step up and the step down (at least one unit of the value).
    pub up: f64,
    pub down: f64,
    pub at_least: f64,
    pub at_most: f64,
}

/// A law's next value, clamped, and what it said.
#[derive(Debug, Clone, PartialEq)]
pub struct Next {
    /// Inside `[at_least, at_most]`, always.
    pub value: f64,
    /// What the law asked for before the bounds: above `at_most` it is the
    /// figure a unit replacement would have to meet.
    pub wanted: f64,
    /// `at-least` or `at-most`, when a bound held it.
    pub clamped_by: Option<&'static str>,
    pub why: String,
}

/// Clamp to the revision's bounds, saying which one held.
pub fn clamp(value: f64, at_least: f64, at_most: f64) -> (f64, Option<&'static str>) {
    let (lo, hi) = (at_least.min(at_most), at_most.max(at_least));
    if value.is_nan() {
        return (lo, Some("at-least"));
    }
    if value > hi {
        (hi, Some("at-most"))
    } else if value < lo {
        (lo, Some("at-least"))
    } else {
        (value, None)
    }
}

fn finish(r: &Reading, wanted: f64, why: String) -> Next {
    let (value, clamped_by) = clamp(wanted, r.at_least, r.at_most);
    Next {
        value,
        wanted,
        clamped_by,
        why,
    }
}

/// The next value under `law`. A law with no signal, or no line to hold it
/// to, holds the value (the caller decides what a lost signal does first);
/// `follow-ratio` is [`follow`], which needs the partner pool.
pub fn next(law: Law, r: &Reading) -> Next {
    let (Some(signal), Some(line)) = (r.signal, r.line.filter(|l| *l > 0.0)) else {
        return finish(
            r,
            r.now,
            format!("`{}` holds: nothing to hold the signal to", law.word()),
        );
    };
    let ratio = signal / line;
    match law {
        Law::AtLeastQuantile => at_least_quantile(r, signal, line, ratio),
        Law::TargetTrack | Law::FollowRatio => target_track(r, signal, line, ratio, law),
        Law::StepBounded => step_bounded(r, signal, line),
    }
}

fn at_least_quantile(r: &Reading, signal: f64, line: f64, ratio: f64) -> Next {
    if signal > line {
        let base = r.now.max(1.0);
        let wanted = (base * ratio).ceil().max(r.now + 1.0);
        return finish(
            r,
            wanted,
            format!("`at-least-quantile`: {signal} is over its line {line}, so {wanted} keep it under"),
        );
    }
    // Shrink by one step only if the same load over fewer still stays under
    // the line.
    let fewer = r.now - r.down;
    if fewer >= 1.0 && signal * r.now / fewer <= line {
        return finish(
            r,
            fewer,
            format!("`at-least-quantile`: {signal} stays under its line {line} with {fewer}"),
        );
    }
    finish(
        r,
        r.now,
        format!("`at-least-quantile`: {signal} is under its line {line}; one fewer would not be"),
    )
}

fn target_track(r: &Reading, signal: f64, line: f64, ratio: f64, law: Law) -> Next {
    if law == Law::TargetTrack && (ratio - 1.0).abs() <= TOLERANCE {
        return finish(
            r,
            r.now,
            format!("`target-track`: {signal} is within a tenth of its target {line}"),
        );
    }
    let base = if r.now > 0.0 { r.now } else { 1.0 };
    let wanted = (base * ratio).ceil();
    finish(
        r,
        wanted,
        format!("`{}`: {signal} against {line} asks for {wanted}", law.word()),
    )
}

fn step_bounded(r: &Reading, signal: f64, line: f64) -> Next {
    if signal > line {
        let wanted = r.now + r.up.max(1.0);
        finish(
            r,
            wanted,
            format!("`step-bounded`: {signal} is over {line}, one step up"),
        )
    } else if signal < line {
        let wanted = r.now - r.down.max(1.0);
        finish(
            r,
            wanted,
            format!("`step-bounded`: {signal} is under {line}, one step down"),
        )
    } else {
        finish(r, r.now, format!("`step-bounded`: {signal} is on its line"))
    }
}

/// `follow-ratio` with no signal of its own: the ratio this value holds to
/// the partner's now, carried to the partner's next value.
pub fn follow(r: &Reading, partner_now: f64, partner_next: f64) -> Next {
    if partner_now <= 0.0 {
        return finish(
            r,
            r.now,
            "`follow-ratio`: the pool it follows runs none, so the ratio is not known".to_string(),
        );
    }
    let wanted = (r.now * partner_next / partner_now).ceil();
    finish(
        r,
        wanted,
        format!(
            "`follow-ratio`: keeps {} to {partner_now}, so {wanted} to {partner_next}",
            r.now
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(now: f64, signal: Option<f64>, line: Option<f64>) -> Reading {
        Reading {
            now,
            signal,
            line,
            up: 1.0,
            down: 1.0,
            at_least: 1.0,
            at_most: 10.0,
        }
    }

    #[test]
    fn a_clamp_names_the_bound_that_held() {
        assert_eq!(clamp(12.0, 1.0, 10.0), (10.0, Some("at-most")));
        assert_eq!(clamp(0.0, 1.0, 10.0), (1.0, Some("at-least")));
        assert_eq!(clamp(5.0, 1.0, 10.0), (5.0, None));
        assert_eq!(clamp(f64::NAN, 1.0, 10.0).0, 1.0);
    }

    /// Mutation, measured: dropping the tolerance band makes target-track
    /// move on a signal a twentieth off its target, and the hold fails.
    #[test]
    fn target_track_is_proportional_and_holds_inside_its_band() {
        let n = next(Law::TargetTrack, &reading(4.0, Some(30.0), Some(10.0)));
        assert_eq!(n.value, 10.0);
        assert_eq!(n.wanted, 12.0);
        assert_eq!(n.clamped_by, Some("at-most"));
        let held = next(Law::TargetTrack, &reading(4.0, Some(10.5), Some(10.0)));
        assert_eq!(held.value, 4.0);
        let down = next(Law::TargetTrack, &reading(4.0, Some(5.0), Some(10.0)));
        assert_eq!(down.value, 2.0);
    }

    /// Mutation, measured: letting at-least-quantile shrink whenever the
    /// quantile is under its line (without asking whether one fewer keeps
    /// it there) fails the second assertion.
    #[test]
    fn at_least_quantile_grows_at_once_and_shrinks_only_when_safe() {
        let up = next(Law::AtLeastQuantile, &reading(4.0, Some(1.5), Some(1.0)));
        assert_eq!(up.value, 6.0);
        let tight = next(Law::AtLeastQuantile, &reading(4.0, Some(0.9), Some(1.0)));
        assert_eq!(tight.value, 4.0, "0.9 × 4 / 3 is over the line");
        let room = next(Law::AtLeastQuantile, &reading(4.0, Some(0.5), Some(1.0)));
        assert_eq!(room.value, 3.0);
    }

    #[test]
    fn step_bounded_moves_one_step_toward_its_line() {
        let mut r = reading(4.0, Some(2.0), Some(1.0));
        r.up = 2.0;
        assert_eq!(next(Law::StepBounded, &r).value, 6.0);
        assert_eq!(next(Law::StepBounded, &reading(4.0, Some(0.5), Some(1.0))).value, 3.0);
        assert_eq!(next(Law::StepBounded, &reading(4.0, Some(1.0), Some(1.0))).value, 4.0);
    }

    #[test]
    fn follow_ratio_carries_the_ratio_to_the_partners_next_value() {
        assert_eq!(follow(&reading(2.0, None, None), 4.0, 8.0).value, 4.0);
        assert_eq!(follow(&reading(2.0, None, None), 0.0, 8.0).value, 2.0);
    }

    #[test]
    fn a_law_with_no_signal_or_no_line_holds() {
        for law in Law::ALL {
            assert_eq!(next(law, &reading(3.0, None, Some(1.0))).value, 3.0);
            assert_eq!(next(law, &reading(3.0, Some(5.0), None)).value, 3.0);
        }
    }

    /// The kernel's own half of "never outside the revision's bounds": over a
    /// sweep of values, signals and lines, every law's next value is inside
    /// them. Mutation, measured: returning `wanted` instead of the clamped
    /// value from `finish` fails at the first sweep point past `at_most`.
    #[test]
    fn no_law_leaves_its_bounds_over_a_sweep() {
        for law in Law::ALL {
            for now in 0..=12 {
                for signal in [0.0, 0.3, 0.95, 1.0, 1.05, 2.0, 7.5, 1e9] {
                    for line in [0.5, 1.0, 3.0] {
                        let r = Reading {
                            now: f64::from(now),
                            signal: Some(signal),
                            line: Some(line),
                            up: 3.0,
                            down: 2.0,
                            at_least: 2.0,
                            at_most: 9.0,
                        };
                        let n = next(law, &r);
                        assert!((2.0..=9.0).contains(&n.value), "{law:?} {r:?} → {n:?}");
                        let f = follow(&r, 3.0, signal * 5.0);
                        assert!((2.0..=9.0).contains(&f.value), "{law:?} follow {r:?} → {f:?}");
                    }
                }
            }
        }
    }
}
