//! **A spread of measured values** (docs/101 §4.11d): the smallest, the
//! typical, the p95 and the largest of what a trace measured.
//!
//! Every figure is a value the trace holds — never one computed between two
//! of them — so a spread written into `expects.yaml` is measured, not
//! estimated:
//!
//! - `at-least` is the smallest value and `at-most` the largest;
//! - `typical` is the median, the lower middle value when the count is even;
//! - `p95` is the nearest-rank 95th percentile: the value at rank
//!   ⌈0.95 · n⌉ of the values in order, so ninety-five in a hundred are no
//!   larger than it.
//!
//! The values are put in order with `f64::total_cmp`, so the answer never
//! depends on the order they were given in.

use super::Spread;

/// The spread of `values`, or `None` when there are none (or one is not a
/// number).
pub fn of(values: &[f64]) -> Option<Spread> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(Spread {
        at_least: v[0],
        typical: v[(n - 1) / 2],
        p95: v[rank(n, 95) - 1],
        at_most: v[n - 1],
        samples: n as u64,
    })
}

/// The spread of whole numbers.
pub fn of_counts(values: &[u64]) -> Option<Spread> {
    of(&values.iter().map(|v| *v as f64).collect::<Vec<_>>())
}

/// The nearest rank of the `percent`th percentile of `n` values, from 1.
fn rank(n: usize, percent: usize) -> usize {
    (n * percent).div_ceil(100).max(1)
}

/// The mean of `values`, for printing beside a spread (never a figure a
/// promise or a cache is held to: docs/101 test 13).
pub fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

/// A figure as it is printed and written: a whole number without a fraction,
/// anything else to at most three places, trailing zeros dropped.
pub fn figure(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let text = format!("{v:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A number of seconds as a length of time the specification reads: `45s`,
/// `44.6s`, `0.25s`.
pub fn seconds(v: f64) -> String {
    format!("{}s", figure(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: a p95 taken at index `0.95 · n` (rounded down)
    /// instead of the nearest rank gives 20 for twenty values and fails the
    /// second assertion; a median averaging the two middle values gives 10.5
    /// and fails the third.
    #[test]
    fn every_figure_is_a_value_that_was_measured() {
        let twenty: Vec<f64> = (1..=20).map(f64::from).collect();
        let s = of(&twenty).unwrap();
        assert_eq!((s.at_least, s.at_most, s.samples), (1.0, 20.0, 20));
        assert_eq!(s.p95, 19.0, "rank ⌈0.95·20⌉ = 19");
        assert_eq!(s.typical, 10.0, "the lower middle of an even count");
        let one = of(&[7.0]).unwrap();
        assert_eq!((one.at_least, one.typical, one.p95, one.at_most), (7.0, 7.0, 7.0, 7.0));
        assert!(of(&[]).is_none());
        assert!(of(&[1.0, f64::NAN]).is_none());
    }

    /// Mutation, measured: sorting by `partial_cmp().unwrap_or(Equal)` on
    /// equal inputs passes too, so the shuffled order is the one held here:
    /// leaving the values unsorted fails it.
    #[test]
    fn the_order_values_come_in_changes_nothing() {
        let a = of(&[5.0, 1.0, 9.0, 3.0, 7.0]).unwrap();
        let b = of(&[9.0, 7.0, 5.0, 3.0, 1.0]).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.typical, 5.0);
    }

    #[test]
    fn figures_are_printed_as_the_specification_reads_them() {
        assert_eq!(figure(45.0), "45");
        assert_eq!(figure(44.6), "44.6");
        assert_eq!(seconds(0.25), "0.25s");
        assert_eq!(crate::duration(&seconds(44.6)), Some(std::time::Duration::from_millis(44_600)));
    }
}
