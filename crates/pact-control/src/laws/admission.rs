//! **Shedding** (`route.admits.sheds-when`, `sheds-first`; docs/101
//! §4.11i, §11 phase 4): the gateway's half, as a pure function. When the
//! one measured value `sheds-when` names crosses its line, new requests are
//! turned away, the caller classes `sheds-first` lists first, in its order.
//!
//! The condition is one atom (AD-16): the named value, summed up by one
//! member of the statistics kernel (and the quantile, for a percentile),
//! compared with one figure. A value the observed state does not know sheds
//! nothing: turning every request away because a reading is missing would be
//! an outage the author never asked for, so the gate stays open and says why.

use crate::change::{Comparator, HoldCondition};
use crate::observed::MetricSample;

/// What the gateway does with a new request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    Admit,
    /// Shed, these caller classes first, in order.
    Shed {
        first: Vec<String>,
    },
}

/// The decision and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub admission: Admission,
    pub why: String,
}

/// The sample `when` names, by name, statistic, quantile and window (the
/// window only when the condition says one).
fn reading<'a>(when: &HoldCondition, metrics: &'a [MetricSample]) -> Option<&'a MetricSample> {
    let mut named: Vec<&MetricSample> = metrics
        .iter()
        .filter(|m| m.name == when.name && m.statistic == when.statistic)
        .filter(|m| when.at.is_none() || m.at == when.at)
        .filter(|m| when.over.is_none() || m.over == when.over)
        .collect();
    named.sort_by(|a, b| (&a.at, &a.over).cmp(&(&b.at, &b.over)));
    named.into_iter().next()
}

/// Admit, or shed, by `sheds-when` over the observed metrics.
pub fn admit(when: &HoldCondition, sheds_first: &[String], metrics: &[MetricSample]) -> Admitted {
    let name = &when.name;
    let Some(value) = reading(when, metrics).and_then(|m| m.value) else {
        return Admitted {
            admission: Admission::Admit,
            why: format!("'{name}' is not known, so nothing is shed"),
        };
    };
    let (crossed, said) = match when.comparator {
        Comparator::MoreThan(line) => (value > line, format!("{value} against more than {line}")),
        Comparator::LessThan(line) => (value < line, format!("{value} against less than {line}")),
        // A promise that must stay kept is broken when its reading is zero.
        Comparator::Kept => (value <= 0.0, format!("kept reads {value}")),
    };
    if crossed {
        Admitted {
            admission: Admission::Shed {
                first: sheds_first.to_vec(),
            },
            why: format!("'{name}' crossed its line ({said}): shedding"),
        }
    } else {
        Admitted {
            admission: Admission::Admit,
            why: format!("'{name}' is inside its line ({said})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when(comparator: Comparator) -> HoldCondition {
        HoldCondition {
            name: "queue-wait".to_string(),
            over: Some("1m".to_string()),
            statistic: "percentile".to_string(),
            at: Some("p95".to_string()),
            comparator,
        }
    }

    fn sample(value: Option<f64>) -> MetricSample {
        MetricSample {
            name: "queue-wait".to_string(),
            statistic: "percentile".to_string(),
            at: Some("p95".to_string()),
            over: Some("1m".to_string()),
            value,
            samples: 50,
            revision: None,
        }
    }

    /// Mutation, measured: comparing the other way (`value < line` for
    /// `more-than`) admits on a busy reading, and this test fails.
    #[test]
    fn a_reading_over_its_line_sheds_the_classes_named_first() {
        let first = vec!["batch".to_string(), "free-tier".to_string()];
        let busy = admit(&when(Comparator::MoreThan(2.0)), &first, &[sample(Some(3.5))]);
        assert_eq!(busy.admission, Admission::Shed { first: first.clone() });
        let calm = admit(&when(Comparator::MoreThan(2.0)), &first, &[sample(Some(1.0))]);
        assert_eq!(calm.admission, Admission::Admit);
    }

    /// Mutation, measured: shedding when the value is unknown fails the
    /// first assertion.
    #[test]
    fn an_unknown_reading_sheds_nothing_and_says_so() {
        let a = admit(&when(Comparator::MoreThan(2.0)), &[], &[sample(None)]);
        assert_eq!(a.admission, Admission::Admit);
        assert!(a.why.contains("not known"));
        let other_window = MetricSample {
            over: Some("5m".to_string()),
            ..sample(Some(9.0))
        };
        assert_eq!(
            admit(&when(Comparator::MoreThan(2.0)), &[], &[other_window]).admission,
            Admission::Admit
        );
    }

    #[test]
    fn less_than_and_kept_read_their_way() {
        let low = admit(&when(Comparator::LessThan(0.5)), &[], &[sample(Some(0.2))]);
        assert_eq!(low.admission, Admission::Shed { first: Vec::new() });
        let kept = admit(&when(Comparator::Kept), &[], &[sample(Some(1.0))]);
        assert_eq!(kept.admission, Admission::Admit);
        let broken = admit(&when(Comparator::Kept), &[], &[sample(Some(0.0))]);
        assert!(matches!(broken.admission, Admission::Shed { .. }));
    }
}
