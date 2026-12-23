//! **Control laws** (docs/102 §6.1 C9, §8.3, §8.7): the controller's two
//! lanes as pure functions. The count lane moves each pool's count inside
//! its bounds and the ratio between pools, jointly; the tuner lane steers a
//! `tuned` value inside its range and never across an answer class. One
//! writer per field, read off `spec/serving-change.yaml` `writers:`.
//!
//! Owner: slice S8. The foundation wrote the types and the stubs; S8 fills
//! the bodies and may add private submodules, and public ones only below
//! the marker at the end of this file.

use std::time::Duration;

use crate::observed::MetricSample;

/// The law kernel (`spec/kernel.yaml` `kernels.laws`, the schema's
/// `decision.law`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Law {
    AtLeastQuantile,
    TargetTrack,
    StepBounded,
    FollowRatio,
}

impl Law {
    pub const ALL: [Law; 4] = [Law::AtLeastQuantile, Law::TargetTrack, Law::StepBounded, Law::FollowRatio];
    pub const WORDS: &'static [&'static str] = &["at-least-quantile", "target-track", "step-bounded", "follow-ratio"];

    pub fn word(self) -> &'static str {
        match self {
            Law::AtLeastQuantile => "at-least-quantile",
            Law::TargetTrack => "target-track",
            Law::StepBounded => "step-bounded",
            Law::FollowRatio => "follow-ratio",
        }
    }

    pub fn from_word(word: &str) -> Option<Law> {
        Law::ALL.into_iter().find(|l| l.word() == word.trim())
    }
}

/// Which of the observed samples a law reads: a metric, and the statistic,
/// percentile and window it is read at. A part left out matches any sample.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measure {
    pub name: Option<String>,
    pub statistic: Option<String>,
    pub at: Option<String>,
    pub over: Option<String>,
}

impl Measure {
    /// The metric `name`, however it is measured.
    pub fn named(name: &str) -> Measure {
        Measure {
            name: Some(name.to_string()),
            ..Measure::default()
        }
    }

    fn holds(&self, m: &MetricSample) -> bool {
        self.name.as_ref().is_none_or(|n| *n == m.name)
            && self.statistic.as_ref().is_none_or(|s| *s == m.statistic)
            && (self.at.is_none() || self.at == m.at)
            && (self.over.is_none() || self.over == m.over)
    }

    /// The first known value of the samples it matches, in a fixed order.
    pub fn value(&self, metrics: &[MetricSample]) -> Option<f64> {
        let mut found: Vec<&MetricSample> = metrics.iter().filter(|m| self.holds(m)).collect();
        found.sort_by(|a, b| (&a.name, &a.statistic, &a.at, &a.over).cmp(&(&b.name, &b.statistic, &b.at, &b.over)));
        found.iter().find_map(|m| m.value)
    }

    /// The metric, and the percentile it is read at when one is said.
    pub fn said(&self) -> String {
        let name = self.name.clone().unwrap_or_default();
        self.at.as_ref().map_or(name.clone(), |at| format!("{name} at {at}"))
    }
}

/// The controller's two single writers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lane {
    Count,
    Tuner,
}

impl Lane {
    /// As `spec/serving-change.yaml` `writers:` names them.
    pub const WORDS: &'static [&'static str] = &["count-lane", "tuner-lane"];

    pub fn word(self) -> &'static str {
        match self {
            Lane::Count => "count-lane",
            Lane::Tuner => "tuner-lane",
        }
    }
}

/// One `replicas.ratio` line.
#[derive(Debug, Clone, PartialEq)]
pub struct RatioBound {
    pub of: String,
    pub to: String,
    pub at_least: Option<f64>,
    pub at_most: Option<f64>,
}

/// A `grows-by-at-most` or `shrinks-by-at-most`.
#[derive(Debug, Clone, PartialEq)]
pub struct StepLimit {
    pub count: Option<i64>,
    pub share: Option<f64>,
    pub every: Duration,
}

/// How a pool's count moves (`replica-bounds`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Behaviour {
    /// `(count, running | asleep)`.
    pub kept_warm: Option<(i64, String)>,
    pub yields_first: bool,
    pub settles_up: Option<Duration>,
    pub settles_down: Option<Duration>,
    pub grows_by_at_most: Option<StepLimit>,
    pub shrinks_by_at_most: Option<StepLimit>,
    pub sleeps_after: Option<Duration>,
    pub wakes_with: Option<i64>,
    /// `hold` (when not written) or `floor`.
    pub on_signal_loss: String,
}

/// What the count lane reads of one pool.
#[derive(Debug, Clone, PartialEq)]
pub struct CountInput {
    pub pool: String,
    pub law: Law,
    pub current: i64,
    pub at_least: i64,
    pub at_most: i64,
    pub metrics: Vec<MetricSample>,
    pub ratios: Vec<RatioBound>,
    pub behaviour: Behaviour,
    pub since_last_change: Option<Duration>,
}

/// The count lane's decision for one pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountDecision {
    pub pool: String,
    pub value: i64,
    /// The bound that held it, when one did.
    pub clamped_by: Option<String>,
    pub why: String,
}

/// Every pool's count, decided jointly, the ratios kept, bounds giving way
/// in `conflict_order` (`replicas.when-bounds-conflict`).
///
/// S8: [`count_lane::counts`]; [`count_lane::decide`] and
/// [`count_lane::at_run_time`] take what a pool's inputs alone do not say
/// (lines, the critical-path pool, devices, money, co-writers).
pub fn counts(inputs: &[CountInput], conflict_order: &[String]) -> Vec<CountDecision> {
    count_lane::counts(inputs, conflict_order)
}

/// What the tuner lane reads of one tuned value.
#[derive(Debug, Clone, PartialEq)]
pub struct TuneInput {
    pub path: String,
    pub law: Law,
    /// `decided.<path>.within`.
    pub within: (f64, f64),
    pub current: f64,
    pub metrics: Vec<MetricSample>,
    /// `(from value, answer class)`, ascending: the class the value is in
    /// from each threshold up.
    pub classes_at: Vec<(f64, String)>,
}

/// The tuner lane's decision for one value.
#[derive(Debug, Clone, PartialEq)]
pub struct TuneDecision {
    pub path: String,
    pub value: f64,
    /// The range end or class boundary that held it, when one did.
    pub clamped_by: Option<String>,
    pub why: String,
}

/// The next value of one tuned field, never across the answer class it is
/// in now (`class_now`).
///
/// S8: [`tuner_lane::tune`]; [`tuner_lane::tune_with`] steers it by a line.
pub fn tune(input: &TuneInput, class_now: &str) -> TuneDecision {
    tuner_lane::tune(input, class_now)
}

/// Which lane writes the field at `path` while it serves (`how` is its
/// `decided:` entry's `how`, if any); `None` when the revision writes it.
///
/// S8: read off `spec/serving-change.yaml` `writers:` by [`writer_table`].
pub fn writer_of(path: &str, how: Option<&str>) -> Option<Lane> {
    writer_table::writer_word(path, how).as_deref().and_then(writer_table::lane_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_law_word_is_its_variants_word() {
        assert_eq!(Law::ALL.map(Law::word).to_vec(), Law::WORDS.to_vec());
        assert_eq!(Law::from_word("follow-ratio"), Some(Law::FollowRatio));
    }
}

// ---- S8 submodules ----
pub mod admission;
pub mod count_lane;
pub mod kernel;
pub mod tuner_lane;
pub mod writer_table;
pub use admission::{Admission, Admitted, Shedding, admit, admit_to, sheds};
