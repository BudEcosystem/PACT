//! **The count lane, law by law and behaviour by behaviour** (docs/102 §6.1
//! C9, §8.7 rules 2 and 11; docs/101 §4.11i): each replica behaviour of a
//! pool, the joint ratio, and the one promise every decision keeps — never
//! a count outside `[at-least, at-most]` while the bounds can hold.
//!
//! Every input is built by hand, so each test names exactly what it reads.
//! The mutation each test was measured against is in its doc comment.

mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use pact_control::laws::Measure;
use pact_control::laws::count_lane::{self, Extra, Joint, Signal, Spend};
use pact_control::laws::{Behaviour, CountInput, Law, RatioBound, StepLimit};
use pact_control::observed::MetricSample;

fn metric(name: &str, value: Option<f64>) -> MetricSample {
    MetricSample {
        name: name.to_string(),
        statistic: "mean".to_string(),
        over: Some("1m".to_string()),
        value,
        samples: if value.is_some() { 100 } else { 0 },
        ..MetricSample::default()
    }
}

fn pool(name: &str, law: Law, current: i64, bounds: (i64, i64), signal: Option<f64>) -> CountInput {
    CountInput {
        pool: name.to_string(),
        law,
        current,
        at_least: bounds.0,
        at_most: bounds.1,
        metrics: vec![metric("load", signal)],
        ratios: Vec::new(),
        behaviour: Behaviour::default(),
        since_last_change: None,
    }
}

fn line(name: &str, line: f64) -> Extra {
    Extra {
        signal: Some(Signal {
            reads: Measure::named(name),
            line,
        }),
        devices_per_member: 1.0,
        ..Extra::default()
    }
}

fn one(input: CountInput, extra: Extra) -> pact_control::laws::CountDecision {
    let extras = BTreeMap::from([(input.pool.clone(), extra)]);
    let out = count_lane::decide(&[input], &extras, &Joint::default(), &[]);
    out.decisions.into_iter().next().expect("one decision")
}

/// Mutation, measured: skipping the settle window (`inside(b.settles_up)`
/// always false) grows the pool inside it and the first assertion fails.
#[test]
fn no_move_inside_the_settle_window() {
    let mut p = pool("writers", Law::TargetTrack, 4, (1, 16), Some(20.0));
    p.behaviour.settles_up = Some(Duration::from_secs(30));
    p.since_last_change = Some(Duration::from_secs(10));
    let d = one(p.clone(), line("load", 10.0));
    assert_eq!(d.value, 4, "{d:?}");
    assert_eq!(d.clamped_by.as_deref(), Some("settles-for.up"));
    p.since_last_change = Some(Duration::from_secs(31));
    assert_eq!(one(p, line("load", 10.0)).value, 8);
}

/// Mutation, measured: not limiting a step (`want > now + n` never taken)
/// lets the count jump from 4 to 12 and the first assertion fails.
#[test]
fn a_step_is_limited_and_none_is_taken_inside_its_every() {
    let mut p = pool("writers", Law::TargetTrack, 4, (1, 16), Some(30.0));
    p.behaviour.grows_by_at_most = Some(StepLimit {
        count: Some(2),
        share: None,
        every: Duration::from_secs(60),
    });
    let d = one(p.clone(), line("load", 10.0));
    assert_eq!(d.value, 6, "{d:?}");
    assert_eq!(d.clamped_by.as_deref(), Some("grows-by-at-most"));
    p.since_last_change = Some(Duration::from_secs(20));
    assert_eq!(one(p.clone(), line("load", 10.0)).value, 4, "inside `every`, no growth");
    // A share of the count now.
    p.since_last_change = None;
    p.current = 8;
    p.behaviour.shrinks_by_at_most = Some(StepLimit {
        count: None,
        share: Some(0.25),
        every: Duration::from_secs(60),
    });
    p.metrics = vec![metric("load", Some(1.0))];
    assert_eq!(one(p, line("load", 10.0)).value, 6, "a quarter of eight is two");
}

/// Mutation, measured: letting a pool go to zero whenever its law asks
/// (dropping the `sleeps-after` test) sleeps the pool with `at-least: 0` and
/// no idle time, and the first assertion fails.
#[test]
fn a_pool_sleeps_only_idle_past_sleeps_after_and_wakes_with_its_number() {
    let mut p = pool("painters", Law::TargetTrack, 2, (0, 8), Some(0.0));
    p.behaviour.sleeps_after = Some(Duration::from_secs(300));
    let mut e = line("load", 10.0);
    let d = one(p.clone(), e.clone());
    assert_eq!(d.value, 1, "not idle long enough: {d:?}");
    e.idle_for = Some(Duration::from_secs(301));
    let d = one(p.clone(), e.clone());
    assert_eq!(d.value, 0, "{d:?}");
    // A floor above zero never sleeps.
    let mut floored = p.clone();
    floored.at_least = 1;
    assert_eq!(one(floored, e.clone()).value, 1);
    // Asleep, a request arrives: it wakes with `wakes-with`.
    p.current = 0;
    p.behaviour.wakes_with = Some(3);
    p.metrics = vec![metric("load", Some(4.0))];
    let d = one(p, e);
    assert_eq!(d.value, 3, "{d:?}");
}

/// Mutation, measured: ignoring `when-it-runs-out` (growth allowed past the
/// ceiling) grows the pool to 8 and the first assertion fails.
#[test]
fn a_spent_ceiling_stops_growth_and_shrinks_when_told() {
    let p = pool("writers", Law::TargetTrack, 4, (2, 16), Some(20.0));
    let mut e = line("load", 10.0);
    e.spend = Some(Spend {
        at_most: 400.0,
        spent: 400.0,
        resets_every: Duration::from_secs(86_400),
        since_reset: Some(Duration::from_secs(3_600)),
        per_member: None,
        when_it_runs_out: "hold-at-floor".to_string(),
    });
    let d = one(p.clone(), e.clone());
    assert_eq!(d.value, 4, "{d:?}");
    assert_eq!(d.clamped_by.as_deref(), Some("spends-at-most"));
    if let Some(s) = e.spend.as_mut() {
        s.when_it_runs_out = "shrink-to-floor".to_string();
    }
    assert_eq!(one(p.clone(), e.clone()).value, 2);
    // A new period: nothing spent yet; the money left pays for two more.
    if let Some(s) = e.spend.as_mut() {
        s.since_reset = Some(Duration::from_secs(86_400));
        s.at_most = 100.0;
        s.per_member = Some(50.0);
    }
    assert_eq!(one(p, e).value, 6);
}

/// Mutation, measured: reading a lost signal as zero load (the law runs on
/// `None`) shrinks the pool on `hold`, and the first assertion fails.
#[test]
fn a_lost_signal_holds_or_goes_to_the_floor() {
    let p = pool("writers", Law::TargetTrack, 6, (2, 16), None);
    let d = one(p.clone(), line("load", 10.0));
    assert_eq!(d.value, 6, "{d:?}");
    assert!(d.why.contains("on-signal-loss: hold"), "{d:?}");
    let mut floor = p;
    floor.behaviour.on_signal_loss = "floor".to_string();
    assert_eq!(one(floor, line("load", 10.0)).value, 2);
}

/// Mutation, measured: adding the members kept warm before the law runs
/// (the law sees them as serving) drifts the count up each decision and the
/// second assertion fails.
#[test]
fn members_kept_warm_sit_on_top_of_the_load_and_sleep_only_where_they_can() {
    let mut p = pool("writers", Law::TargetTrack, 5, (1, 16), Some(10.0));
    p.behaviour.kept_warm = Some((1, "asleep".to_string()));
    let d = one(p.clone(), line("load", 10.0));
    assert_eq!(d.value, 5, "four serve at their target, one kept warm: {d:?}");
    assert!(d.why.contains("kept warm and running"), "no memory.release: {d:?}");
    let mut e = line("load", 10.0);
    e.may_sleep = true;
    let d = one(p.clone(), e);
    assert_eq!(d.value, 5);
    assert!(d.why.contains("kept warm, asleep"), "{d:?}");
    p.metrics = vec![metric("load", Some(20.0))];
    assert_eq!(one(p, line("load", 10.0)).value, 9, "eight serve, one warm");
}

/// Mutation, measured: giving devices back from every pool (dropping the
/// `yields_first` test) takes them from `answers` — first by name — and the
/// second assertion fails.
#[test]
fn a_pool_that_yields_first_gives_devices_back_first() {
    let answers = pool("answers", Law::TargetTrack, 6, (1, 16), Some(10.0));
    let mut prompts = pool("prompts", Law::TargetTrack, 6, (1, 8), Some(10.0));
    prompts.behaviour.yields_first = true;
    let extras = BTreeMap::from([("answers".to_string(), line("load", 10.0)), ("prompts".to_string(), line("load", 10.0))]);
    let joint = Joint {
        devices_short: 4,
        ..Joint::default()
    };
    let out = count_lane::decide(&[answers, prompts], &extras, &joint, &[]);
    let by: BTreeMap<_, _> = out.decisions.iter().map(|d| (d.pool.as_str(), d.value)).collect();
    assert_eq!(by["prompts"], 2, "{out:?}");
    assert_eq!(by["answers"], 6, "{out:?}");
    assert!(out.events.iter().any(|e| e.what == "yielded"), "{out:?}");
}

/// The foundation's entry (`laws::counts` once integration points it at
/// `count_lane::counts`, request S8-R1) decides with nothing beyond the inputs: the ratio
/// is kept, a lost signal (the first metric, unknown) holds.
#[test]
fn counts_alone_keeps_the_ratio_and_the_bounds() {
    let ratio = RatioBound {
        of: "readers".to_string(),
        to: "writers".to_string(),
        at_least: Some(0.5),
        at_most: Some(2.0),
    };
    let mut readers = pool("readers", Law::FollowRatio, 1, (1, 8), None);
    readers.metrics.clear();
    readers.ratios = vec![ratio.clone()];
    let mut writers = pool("writers", Law::TargetTrack, 6, (1, 16), None);
    writers.ratios = vec![ratio];
    let decided = count_lane::counts(&[writers, readers], &[]);
    let by: BTreeMap<_, _> = decided.iter().map(|d| (d.pool.as_str(), d.value)).collect();
    assert_eq!(by["writers"], 6);
    assert_eq!(by["readers"], 3, "a half of six, raised to keep the ratio: {decided:?}");
    assert_eq!(decided[0].pool, "readers", "sorted by pool");
}

/// No decision is ever outside `[at-least, at-most]` while the bounds can
/// hold, over a sweep of laws, counts now, signals, behaviours and ratios.
///
/// Mutation, measured: removing both clamps — stage 3's
/// (`kernel::clamp(want, floor, ceiling)` → `want`) and the joint stage's
/// clamp to the solver's ranges in `place` — fails at the first signal that
/// asks past `at-most`. Either one removed alone is caught by the other,
/// and this test passes: the two are deliberate belts and braces.
#[test]
fn no_count_leaves_its_bounds_over_a_sweep() {
    let ratio = RatioBound {
        of: "readers".to_string(),
        to: "writers".to_string(),
        at_least: Some(0.25),
        at_most: Some(4.0),
    };
    let mut checked = 0;
    for law in Law::ALL {
        for now in [0, 1, 2, 5, 8, 13, 16, 40] {
            for signal in [None, Some(0.0), Some(3.0), Some(10.0), Some(55.0), Some(1e6)] {
                for since in [None, Some(5), Some(600)] {
                    for shape in 0..4 {
                        let mut readers = pool("readers", law, now / 2, (1, 8), signal);
                        let mut writers = pool("writers", Law::TargetTrack, now, (2, 16), signal.map(|s| s * 2.0));
                        readers.ratios = vec![ratio.clone()];
                        writers.ratios = vec![ratio.clone()];
                        for p in [&mut readers, &mut writers] {
                            p.since_last_change = since.map(Duration::from_secs);
                            match shape {
                                1 => p.behaviour.kept_warm = Some((3, "running".to_string())),
                                2 => {
                                    p.behaviour.grows_by_at_most = Some(StepLimit { count: Some(5), share: None, every: Duration::from_secs(60) });
                                    p.behaviour.shrinks_by_at_most = Some(StepLimit { count: None, share: Some(0.5), every: Duration::from_secs(60) });
                                    p.behaviour.on_signal_loss = "floor".to_string();
                                }
                                3 => {
                                    p.behaviour.settles_up = Some(Duration::from_secs(30));
                                    p.behaviour.yields_first = true;
                                }
                                _ => {}
                            }
                        }
                        let extras = BTreeMap::from([
                            ("readers".to_string(), line("load", 4.0)),
                            ("writers".to_string(), line("load", 4.0)),
                        ]);
                        let joint = Joint {
                            devices_at_most: Some(40),
                            devices_available: None,
                            devices_short: if shape == 3 { 3 } else { 0 },
                        };
                        let out = count_lane::decide(&[readers.clone(), writers.clone()], &extras, &joint, &[]);
                        for d in &out.decisions {
                            let (lo, hi) = if d.pool == "readers" { (1, 8) } else { (2, 16) };
                            assert!((lo..=hi).contains(&d.value), "{law:?} now {now} signal {signal:?} shape {shape}: {out:?}");
                        }
                        let by: BTreeMap<_, _> = out.decisions.iter().map(|d| (d.pool.as_str(), d.value as f64)).collect();
                        let r = by["readers"] / by["writers"];
                        assert!((0.25..=4.0).contains(&r), "the ratio holds: {out:?}");
                        assert!(by["readers"] + by["writers"] <= 40.0, "the ceiling holds: {out:?}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 1000);
}

/// The same inputs decide the same counts, whatever order they come in.
#[test]
fn the_decision_does_not_depend_on_the_order_of_the_inputs() {
    let a = pool("a", Law::TargetTrack, 3, (1, 9), Some(12.0));
    let b = pool("b", Law::AtLeastQuantile, 2, (1, 9), Some(0.5));
    let extras = BTreeMap::from([("a".to_string(), line("load", 4.0)), ("b".to_string(), line("load", 1.0))]);
    let one = count_lane::decide(&[a.clone(), b.clone()], &extras, &Joint::default(), &[]);
    let two = count_lane::decide(&[b, a], &extras, &Joint::default(), &[]);
    assert_eq!(one.to_json(), two.to_json());
}

/// Mutation, measured: matching samples on the metric's name alone reads the
/// p50 and fails this.
#[test]
fn the_law_reads_the_percentile_the_line_is_held_at() {
    let at = |p: &str, value: f64| MetricSample {
        statistic: "percentile".to_string(),
        at: Some(p.to_string()),
        ..metric("first-reply-within", Some(value))
    };
    let mut p = pool("writers", Law::TargetTrack, 2, (1, 16), None);
    p.metrics = vec![at("p50", 0.4), at("p95", 3.0)];
    let mut extra = line("first-reply-within", 1.0);
    let reads = &mut extra.signal.as_mut().unwrap().reads;
    (reads.statistic, reads.at) = (Some("percentile".to_string()), Some("p95".to_string()));
    assert!(one(p.clone(), extra.clone()).value > 2);
    // With no p95 observed, the p50 is not taken for it.
    p.metrics.pop();
    let d = one(p, extra);
    assert_eq!(d.value, 2, "{d:?}");
    assert!(d.why.contains("'first-reply-within at p95' is not known"), "{d:?}");
}

/// Mutation, measured: waking a pool with a signal of nothing fails this.
#[test]
fn a_sleeping_pool_nothing_asks_for_stays_asleep() {
    let mut p = pool("writers", Law::TargetTrack, 0, (0, 4), Some(0.0));
    p.behaviour.sleeps_after = Some(Duration::from_secs(300));
    assert_eq!(one(p.clone(), line("load", 10.0)).value, 0);
    p.at_least = 1;
    assert_eq!(one(p.clone(), line("load", 10.0)).value, 1);
    p.at_least = 0;
    p.metrics = vec![metric("load", Some(5.0))];
    assert_eq!(one(p, line("load", 10.0)).value, 1);
}

/// The line a deployment writes beside the signal it follows is the one held;
/// a line handed in by the caller still wins. Counts something else sets are
/// no lane of ours.
#[test]
fn the_line_is_the_deployments_own_and_outside_counts_are_left_alone() {
    const FILE: &str = "deployments/chat-a/deployment.yaml";
    let read = |changes: &[(&str, &str, &str)], lines: &BTreeMap<String, f64>| {
        let c = support::checked(&support::overlay("serving-render-edges", changes));
        assert!(!c.diags.has_errors(), "{}", c.diags.render());
        let (rd, lock) = support::compile(&c, "chat-a");
        let seen = support::running(&rd, &lock, &[]);
        count_lane::read(&c.catalogue(), &rd, &seen, &BTreeMap::new(), lines)
    };
    let held = |r: &count_lane::Read| r.extras["together"].signal.as_ref().map(|s| s.line);
    let none = BTreeMap::new();
    assert_eq!(held(&read(&[], &none)), None, "`queue-depth` is no promise, and nothing gives it a line");
    let written = [(FILE, "follows: queue-depth}", "follows: queue-depth, follows-at: 8}")];
    assert_eq!(held(&read(&written, &none)), Some(8.0));
    assert_eq!(held(&read(&written, &BTreeMap::from([("queue-depth".to_string(), 3.0)]))), Some(3.0));
    let outside = read(&[(FILE, "replicas:\n", "replicas:\n  counted-by: outside\n")], &none);
    assert!(outside.inputs.is_empty() && outside.extras.is_empty());
}
