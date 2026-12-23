//! **The tuner lane** (docs/102 §6.1 C9, §8.7 rule 2; docs/101 §4.10,
//! §4.11h): the sole writer of every `tuned` value, by a law-kernel member,
//! inside `decided.<path>.within` — and **never across an answer class**
//! (docs/102 §15 test 11, its run-time half).
//!
//! A value whose answer class is worse than the class the revision gives
//! now is never chosen: where the law asks for one, the range is cut short
//! of it (for a value counted in whole numbers, the last whole number before
//! the class changes), or, where nothing between the value now and the one
//! asked for keeps the class, the value is held.
//!
//! The class each value is in is not read here: [`classes_at`] asks the
//! checker's own derivation ([`pact_loader::serving::answers::class_of`]) at
//! each value, on a copy of the deployment with the value written in, so a
//! setting's `lossy-values`, `lossy-below` and `lossy` are read one way, by
//! one reader, at check time and at run time. Classes are compared by
//! [`AnswerClass::is_better_than`], the checker's order.

use pact_doc::{Node, Value as DocValue};
use pact_loader::serving::answers::{self, AnswerClass};
use pact_loader::serving::{Catalogue, Merged, text_of};

use super::kernel::{self, Reading};
use super::{Law, Measure, TuneDecision, TuneInput};

/// The line a tuned value's signal is held to, and the step `step-bounded`
/// moves by (one when not said).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Steer {
    pub line: f64,
    pub step: Option<f64>,
    /// The measure held to the line; the parts it leaves out are any.
    pub reads: Measure,
}

/// The foundation's entry: the value held where it is, inside its range
/// and its class (no line to steer it by).
pub fn tune(input: &TuneInput, class_now: &str) -> TuneDecision {
    tune_with(input, class_now, None)
}

/// The class a value is in, by `classes_at` (`(from, class)`, ascending):
/// `None` below the first threshold, where nothing says.
pub fn class_at(classes_at: &[(f64, String)], value: f64) -> Option<&str> {
    classes_at
        .iter()
        .rev()
        .find(|(from, _)| *from <= value)
        .map(|(_, class)| class.as_str())
}

/// Whether `value` would give answers worse than `class_now`. With no
/// classes known, nothing is worse (the checker's static rule holds the
/// range); a value below every threshold, or a class word the checker does
/// not know, is worse — nothing says it is not.
pub fn worse(classes_at: &[(f64, String)], class_now: &str, value: f64) -> bool {
    if classes_at.is_empty() {
        return false;
    }
    let Some(now) = AnswerClass::from_word(class_now) else {
        return true;
    };
    match class_at(classes_at, value).and_then(AnswerClass::from_word) {
        Some(class) => now.is_better_than(class),
        None => true,
    }
}

fn whole(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0
}

/// The next value of one tuned field, steered by its signal
/// against `steer`'s line, cut by its range and its class.
pub fn tune_with(input: &TuneInput, class_now: &str, steer: Option<&Steer>) -> TuneDecision {
    let (lo, hi) = (input.within.0.min(input.within.1), input.within.0.max(input.within.1));
    let signal = steer.map(|s| s.reads.clone()).unwrap_or_default().value(&input.metrics);
    let step = steer.and_then(|s| s.step).unwrap_or(1.0).max(f64::MIN_POSITIVE);
    let reading = Reading {
        now: input.current,
        signal,
        line: steer.map(|s| s.line),
        up: step,
        down: step,
        at_least: lo,
        at_most: hi,
    };
    let law = if input.law == Law::FollowRatio {
        Law::TargetTrack
    } else {
        input.law
    };
    let next = kernel::next(law, &reading);
    let mut why = vec![next.why.clone()];
    let mut clamped_by = next
        .clamped_by
        .map(|b| format!("within.{}", if b == "at-most" { "high" } else { "low" }));
    let asked = next.value;
    let value = if worse(&input.classes_at, class_now, asked) {
        let cut = cut(input, class_now, asked, lo, hi);
        let class = class_at(&input.classes_at, asked).unwrap_or("not known");
        clamped_by = Some(format!("answer-class {class_now}"));
        match cut {
            Some(v) if v != input.current => why.push(format!(
                "{asked} would give `{class}` answers, worse than the `{class_now}` the revision gives: cut to {v}"
            )),
            _ => why.push(format!(
                "{asked} would give `{class}` answers, worse than the `{class_now}` the revision gives: held at {}",
                input.current
            )),
        }
        cut.unwrap_or(input.current)
    } else {
        asked
    };
    TuneDecision {
        path: input.path.clone(),
        value,
        clamped_by,
        why: why.join("; "),
    }
}

/// The value nearest `asked`, on the way from the value now, that keeps the
/// class: `None` when no such value differs from the value now.
fn cut(input: &TuneInput, class_now: &str, asked: f64, lo: f64, hi: f64) -> Option<f64> {
    let now = input.current.clamp(lo, hi);
    let counted = whole(now) && whole(asked) && input.classes_at.iter().all(|(t, _)| whole(*t));
    if worse(&input.classes_at, class_now, now) {
        return nearest_allowed(input, class_now, now, lo, hi);
    }
    // Every place the class may change between the value now and the one
    // asked for, in the order met.
    let mut marks: Vec<f64> = input
        .classes_at
        .iter()
        .map(|(t, _)| *t)
        .filter(|t| (now.min(asked) < *t || *t == asked) && *t <= now.max(asked))
        .collect();
    if asked > now {
        marks.sort_by(f64::total_cmp);
        let first_bad = marks.into_iter().find(|t| worse(&input.classes_at, class_now, *t))?;
        if counted {
            let v = first_bad - 1.0;
            (v > now).then_some(v)
        } else {
            None
        }
    } else {
        // Going down, the class changes below a threshold: the lowest value
        // that keeps it is the threshold of the run the value now is in, or
        // of a run below it that still keeps it.
        marks.sort_by(|a, b| b.total_cmp(a));
        let mut keep = now;
        for t in marks {
            if t > now {
                continue;
            }
            if worse(
                &input.classes_at,
                class_now,
                t - if counted { 1.0 } else { f64::EPSILON * t.abs().max(1.0) },
            ) {
                keep = t;
                break;
            }
            keep = t;
        }
        let v = keep.max(asked);
        (v < now).then_some(v)
    }
}

/// When the value now is itself outside the class (a record moved under a
/// running revision): the allowed value inside the range nearest it.
fn nearest_allowed(input: &TuneInput, class_now: &str, now: f64, lo: f64, hi: f64) -> Option<f64> {
    let mut candidates: Vec<f64> = input
        .classes_at
        .iter()
        .flat_map(|(t, _)| if whole(*t) { vec![*t, *t - 1.0] } else { vec![*t] })
        .filter(|t| (lo..=hi).contains(t))
        .collect();
    candidates.push(lo);
    candidates.push(hi);
    candidates
        .into_iter()
        .filter(|v| !worse(&input.classes_at, class_now, *v))
        .min_by(|a, b| (a - now).abs().total_cmp(&(b - now).abs()).then(a.total_cmp(b)))
}

/// The class `deployment`'s answers are in when the setting at `path`
/// (`pools.<pool>.settings.<name>`) is written as each value of `within`,
/// read by the checker ([`answers::class_of`]) on the work the route answers
/// from (every work, the worst of them, when the route names none). Whole
/// numbers are each asked when the range spans at most 1024 of them; any
/// other range is asked at 257 evenly spaced values. `(from, class)`,
/// ascending, one entry per change of class.
pub fn classes_at(cat: &Catalogue, deployment: &Merged, path: &str, within: (f64, f64)) -> Vec<(f64, String)> {
    let (lo, hi) = (within.0.min(within.1), within.0.max(within.1));
    let Some((pool, setting)) = setting_of(&deployment.node, path) else {
        return Vec::new();
    };
    let values: Vec<f64> = if whole(lo) && whole(hi) && hi - lo <= 1024.0 {
        (0..=((hi - lo) as u64)).map(|k| lo + k as f64).collect()
    } else {
        (0..=256).map(|k| lo + (hi - lo) * f64::from(k) / 256.0).collect()
    };
    let works: Vec<String> = match deployment
        .node
        .get("route")
        .and_then(|r| r.get("answers-from"))
        .and_then(text_of)
    {
        Some(w) => vec![w],
        None => deployment
            .node
            .get("work")
            .and_then(Node::as_map)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default(),
    };
    let mut runs: Vec<(f64, String)> = Vec::new();
    for v in values {
        let written = with_setting(deployment, &pool, &setting, v);
        let class = works
            .iter()
            .map(|w| answers::class_of(cat, &written, w))
            .reduce(AnswerClass::meet)
            .unwrap_or(AnswerClass::ExactUpToNumerics);
        if runs.last().is_none_or(|(_, c)| c != class.word()) {
            runs.push((v, class.word().to_string()));
        }
    }
    runs
}

/// `pools.<pool>.settings.<name>` as `(pool, name)`; `name` may hold dots.
fn setting_of(d: &Node, path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("pools.")?;
    let pools = d.get("pools")?.as_map()?;
    pools.keys().find_map(|pool| {
        let name = rest.strip_prefix(pool.as_str())?.strip_prefix(".settings.")?;
        (!name.is_empty()).then(|| (pool.clone(), name.to_string()))
    })
}

fn shown(v: f64) -> String {
    if whole(v) && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// A copy of `deployment` with the setting written as `value`.
fn with_setting(deployment: &Merged, pool: &str, setting: &str, value: f64) -> Merged {
    let mut copy = deployment.clone();
    let Some(pools) = copy.node.as_map_mut().and_then(|m| m.get_mut("pools")) else {
        return copy;
    };
    let Some(p) = pools.node.as_map_mut().and_then(|m| m.get_mut(pool)) else {
        return copy;
    };
    let span = p.node.span.clone();
    if p.node.get("settings").is_none() {
        p.node
            .insert("settings", span.clone(), Node::map(Default::default(), span.clone()));
    }
    if let Some(settings) = p.node.as_map_mut().and_then(|m| m.get_mut("settings")) {
        let at = settings.node.get(setting).map_or(span.clone(), |n| n.span.clone());
        settings
            .node
            .insert(setting, at.clone(), Node::new(DocValue::Str(shown(value)), at));
    }
    copy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observed::MetricSample;

    fn input(current: f64, within: (f64, f64), classes: &[(f64, &str)], signal: f64) -> TuneInput {
        TuneInput {
            path: "pools.writers.settings.spec.drafts-per-round".to_string(),
            law: Law::StepBounded,
            within,
            current,
            metrics: vec![MetricSample {
                name: "acceptance-rate".to_string(),
                statistic: "share".to_string(),
                value: Some(signal),
                samples: 100,
                ..MetricSample::default()
            }],
            classes_at: classes.iter().map(|(v, c)| (*v, (*c).to_string())).collect(),
        }
    }

    const CLASSES: &[(f64, &str)] = &[(1.0, "verified"), (5.0, "approximate")];

    #[test]
    fn a_value_is_in_the_class_of_the_threshold_below_it() {
        let c: Vec<(f64, String)> = CLASSES.iter().map(|(v, c)| (*v, (*c).to_string())).collect();
        assert_eq!(class_at(&c, 4.0), Some("verified"));
        assert_eq!(class_at(&c, 5.0), Some("approximate"));
        assert_eq!(class_at(&c, 0.5), None);
        assert!(worse(&c, "verified", 6.0));
        assert!(!worse(&c, "approximate", 6.0));
        assert!(!worse(&[], "verified", 6.0));
    }

    /// Mutation, measured: leaving `reads` out of the match fails this.
    #[test]
    fn the_tuner_reads_the_measure_it_is_steered_by() {
        let mut i = input(4.0, (1.0, 8.0), &[], 0.5);
        i.metrics.push(MetricSample {
            name: "accepted-length".to_string(),
            value: Some(3.0),
            ..i.metrics[0].clone()
        });
        let steer = |name: &str| Steer {
            line: 0.7,
            step: Some(1.0),
            reads: Measure::named(name),
        };
        let first = tune_with(&i, "verified", Some(&steer("acceptance-rate")));
        let other = tune_with(&i, "verified", Some(&steer("accepted-length")));
        assert_ne!(first.value, other.value, "{first:?} {other:?}");
    }

    /// Mutation, measured: dropping the `worse` test in `tune_with` lets
    /// the step land on 5 (`approximate`) and the first assertion fails.
    #[test]
    fn the_tuner_never_steps_across_an_answer_class() {
        let steer = Steer {
            line: 0.7,
            step: Some(1.0),
            ..Steer::default()
        };
        let d = tune_with(&input(4.0, (1.0, 8.0), CLASSES, 0.9), "verified", Some(&steer));
        assert_eq!(d.value, 4.0, "{d:?}");
        assert!(
            d.clamped_by.as_deref().is_some_and(|c| c.starts_with("answer-class")),
            "{d:?}"
        );
        let big = Steer {
            line: 0.7,
            step: Some(3.0),
            ..Steer::default()
        };
        let d = tune_with(&input(2.0, (1.0, 8.0), CLASSES, 0.9), "verified", Some(&big));
        assert_eq!(
            d.value, 4.0,
            "cut to the last whole number before the class changes: {d:?}"
        );
        let d = tune_with(&input(3.0, (1.0, 8.0), CLASSES, 0.9), "verified", Some(&steer));
        assert_eq!(d.value, 4.0);
        assert_eq!(d.clamped_by, None);
    }

    #[test]
    fn the_tuner_moves_down_freely_inside_its_class_and_holds_its_range() {
        let steer = Steer {
            line: 0.7,
            step: Some(1.0),
            ..Steer::default()
        };
        let d = tune_with(&input(4.0, (1.0, 8.0), CLASSES, 0.2), "verified", Some(&steer));
        assert_eq!(d.value, 3.0);
        let d = tune_with(&input(1.0, (1.0, 8.0), CLASSES, 0.2), "verified", Some(&steer));
        assert_eq!(d.value, 1.0);
        assert_eq!(d.clamped_by.as_deref(), Some("within.low"));
    }

    #[test]
    fn a_class_that_worsens_going_down_is_not_crossed_either() {
        // `lossy-below`: fewer than 3 changes answers.
        let classes = &[(1.0, "approximate"), (3.0, "exact-up-to-numerics")];
        let steer = Steer {
            line: 0.7,
            step: Some(2.0),
            ..Steer::default()
        };
        let d = tune_with(
            &input(4.0, (1.0, 8.0), classes, 0.2),
            "exact-up-to-numerics",
            Some(&steer),
        );
        assert_eq!(d.value, 3.0, "{d:?}");
    }

    #[test]
    fn with_no_line_the_value_is_held_inside_its_class() {
        let d = tune(&input(4.0, (1.0, 8.0), CLASSES, 0.9), "verified");
        assert_eq!(d.value, 4.0);
        // A record moved under the revision: the value now is outside the
        // class; the nearest value that keeps it is chosen.
        let d = tune(&input(6.0, (1.0, 8.0), CLASSES, 0.9), "verified");
        assert!(d.value < 5.0, "{d:?}");
    }
}
