//! A measured figure at several input lengths (docs/26 §6a): a table of
//! times or rates at lengths, read piecewise-linearly between its points and
//! **never extrapolated** above its top point.
//!
//! Below the lowest point the lowest point's figure is read. Neither curve a
//! measurement publishes gets better as the input grows — `input-seconds`
//! only grows, `output-per-second` only falls (every step reads the whole
//! cache) — so the lowest point is a bound on every shorter input, never a
//! guess past what was measured. Above the top point there is no figure:
//! the top point is the longest input anybody measured.

use pact_doc::Node;
use pact_loader::serving::text_of;

/// Points `(length, figure)`, sorted by length, every length distinct.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    points: Vec<(f64, f64)>,
}

impl Curve {
    /// A curve through `points`; `None` with no point, or a point that is
    /// not a finite figure at or above nothing at a finite length, or a length
    /// given twice: nothing says which of its two figures was measured.
    pub fn new(points: impl IntoIterator<Item = (f64, f64)>) -> Option<Curve> {
        let mut points: Vec<(f64, f64)> = points.into_iter().collect();
        if points.is_empty() || points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite() || *x < 0.0 || *y < 0.0) {
            return None;
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let distinct = points.windows(2).all(|p| p[0].0 != p[1].0);
        distinct.then_some(Curve { points })
    }

    /// A measurement's map of figures keyed by input length
    /// (`input-seconds: {"1000": 0.12}`); `None` when it is not written or
    /// any entry does not read (the checker's refusal).
    pub fn read(node: Option<&Node>) -> Option<Curve> {
        let map = node?.as_map()?;
        let mut points = Vec::new();
        for (key, entry) in map {
            let x = key.trim().parse::<u64>().ok()? as f64;
            let y = text_of(&entry.node)?.parse::<f64>().ok()?;
            points.push((x, y));
        }
        Curve::new(points)
    }

    /// The longest input measured.
    pub fn top(&self) -> f64 {
        self.points.last().map_or(0.0, |p| p.0)
    }

    /// The figure at input length `x`: interpolated between the two points
    /// around it, the lowest point's figure below it, and `None` above the
    /// top point.
    pub fn at(&self, x: f64) -> Option<f64> {
        if !x.is_finite() || x > self.top() {
            return None;
        }
        let first = self.points.first()?;
        if x <= first.0 {
            return Some(first.1);
        }
        let i = self.points.iter().position(|p| p.0 >= x)?;
        let (x1, y1) = self.points[i];
        if x1 == x {
            return Some(y1);
        }
        let (x0, y0) = self.points[i - 1];
        Some(y0 + (y1 - y0) * (x - x0) / (x1 - x0))
    }
}

/// A length of time in seconds as a figure is written: rounded **up** to the
/// millisecond, `412ms` below a second, `1.2s` above. The figure is first
/// held to the microsecond, so arithmetic's last bit never adds a
/// millisecond nobody measured.
pub fn seconds_text(s: f64) -> String {
    let micros = (s * 1e6).round();
    let ms = (micros / 1e3).ceil().max(0.0) as u64;
    if ms < 1000 {
        return format!("{ms}ms");
    }
    let text = format!("{}.{:03}", ms / 1000, ms % 1000);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}s")
}

/// An amount of money with six significant figures, trailing zeros taken
/// off: `0.0000312 USD`.
pub fn money_text(amount: f64, currency: &str) -> String {
    if amount == 0.0 || !amount.is_finite() {
        return format!("0 {currency}");
    }
    let magnitude = amount.abs().log10().floor() as i32;
    let decimals = (5 - magnitude).clamp(0, 15) as usize;
    let text = format!("{amount:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    format!("{text} {currency}")
}
