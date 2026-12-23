//! A measured table is read piecewise-linearly and never extrapolated
//! (docs/26 §6a): between two points, the straight line through them; below
//! the lowest, the lowest point's figure (a bound, since neither published
//! curve gets better as the input grows); above the top point, no figure.

use pact_control::figures::curve::{Curve, money_text, seconds_text};

fn prefill() -> Curve {
    Curve::new([(1000.0, 0.15), (4000.0, 0.45), (16000.0, 1.9), (32000.0, 4.2)]).unwrap()
}

/// Mutation, measured: extending the last segment past the top point
/// (`x > top` no longer `None`) fails the first assertion; reading `None`
/// below the lowest point fails the second.
#[test]
fn interpolation_never_extrapolates() {
    let c = prefill();
    assert_eq!(c.at(32001.0), None, "above the longest input measured there is no figure");
    assert_eq!(c.at(10.0), Some(0.15), "below the lowest point, the lowest point's figure");
    assert_eq!(c.at(32000.0), Some(4.2), "the top point itself is measured");
    assert_eq!(c.top(), 32000.0);
}

/// Mutation, measured: interpolating from the wrong neighbour (`i + 1`)
/// fails the midpoint.
#[test]
fn between_two_points_the_straight_line_through_them() {
    let c = prefill();
    assert!((c.at(2500.0).unwrap() - 0.30).abs() < 1e-12);
    assert!((c.at(3900.0).unwrap() - 0.44).abs() < 1e-12);
    assert_eq!(c.at(4000.0), Some(0.45));
}

/// A point that is not a figure at or above nothing makes no curve; one
/// written out of order is sorted.
#[test]
fn a_table_is_a_curve_only_when_every_point_reads() {
    assert!(Curve::new([]).is_none());
    assert!(Curve::new([(1000.0, -1.0)]).is_none());
    assert!(Curve::new([(1000.0, f64::NAN)]).is_none());
    assert!(Curve::new([(1000.0, 0.1), (1000.0, 0.2)]).is_none(), "one length measured twice");
    let c = Curve::new([(4000.0, 0.4), (1000.0, 0.1)]).unwrap();
    assert_eq!(c.at(1000.0), Some(0.1));
}

/// Mutation, measured: rounding to the nearest millisecond (not up) fails
/// `0.4401`; dropping the microsecond hold fails `0.1 + 0.2`, whose last
/// bit would add a millisecond.
#[test]
fn a_length_of_time_is_rounded_up_to_the_millisecond() {
    assert_eq!(seconds_text(0.1 + 0.2), "300ms");
    assert_eq!(seconds_text(0.44), "440ms");
    assert_eq!(seconds_text(0.15 + 0.30 * 2900.0 / 3000.0), "440ms");
    assert_eq!(seconds_text(0.4401), "441ms");
    assert_eq!(seconds_text(1.2), "1.2s");
    assert_eq!(seconds_text(107.0), "107s");
}

#[test]
fn money_keeps_six_significant_figures() {
    assert_eq!(money_text(10.0, "USD"), "10 USD");
    assert_eq!(money_text(10.0 / (52000.0 * 3600.0), "USD"), "0.0000000534188 USD");
    assert_eq!(money_text(0.0, "EUR"), "0 EUR");
}
