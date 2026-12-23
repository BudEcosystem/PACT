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
//!
//! [`sheds`] reads the two lines off a resolved deployment and [`admit_to`]
//! decides on them. The condition's type has no word for what it measures
//! (docs/102 §17.12, an owner's question), so whoever holds the gate names it;
//! every other word is the deployment's.

use std::collections::BTreeMap;

use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::Value;

use crate::change::plan::condition;
use crate::change::{Comparator, HoldCondition};
use crate::observed::MetricSample;

/// Where a deployment writes when it sheds, and whom first.
const SHEDS_WHEN: &str = "route.admits.sheds-when";
const SHEDS_FIRST: &str = "route.admits.sheds-first";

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

/// A deployment's own shedding lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Shedding {
    pub when: HoldCondition,
    /// The caller classes turned away first, in the order written.
    pub first: Vec<String>,
}

/// The shedding lines of `rd`, about the value `measured` names; `None` when
/// it writes no `sheds-when:`.
///
/// `sheds-when` says when to turn callers away and `revision.holds-if` what
/// must stay true, so the one word they read differently is `kept: yes`: here
/// the promise `measured` names is broken on the far side of its line.
pub fn sheds(rd: &ResolvedDeployment, measured: &str) -> Option<Shedding> {
    let fields: BTreeMap<String, Value> = rd.fields.iter().map(|f| (f.path.clone(), f.value.clone())).collect();
    let written: BTreeMap<String, Value> = fields
        .iter()
        .filter_map(|(path, value)| Some((path.strip_prefix(SHEDS_WHEN)?.strip_prefix('.')?.to_string(), value.clone())))
        .collect();
    if written.is_empty() {
        return None;
    }
    let mut when = condition(measured, &written, &fields);
    if !written.contains_key("less-than") && !written.contains_key("more-than") {
        when.comparator = match when.comparator {
            Comparator::LessThan(line) => Comparator::MoreThan(line),
            Comparator::MoreThan(line) => Comparator::LessThan(line),
            Comparator::Kept => Comparator::Kept,
        };
    }
    let first = fields
        .get(SHEDS_FIRST)
        .and_then(Value::as_array)
        .map(|classes| classes.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    Some(Shedding { when, first })
}

/// Admit to `rd`, or shed, by its own lines over the observed metrics; a
/// deployment that writes no `sheds-when:` admits.
pub fn admit_to(rd: &ResolvedDeployment, measured: &str, metrics: &[MetricSample]) -> Admitted {
    match sheds(rd, measured) {
        Some(s) => admit(&s.when, &s.first, metrics),
        None => Admitted {
            admission: Admission::Admit,
            why: format!("'{}' writes no `sheds-when:`, so nothing is shed", rd.deployment),
        },
    }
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
