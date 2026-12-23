//! **Decode starved by prefill: counts move, within their bounds** (docs/102
//! §10: "decode starved by prefill — C9 within `bounded` — C9 writes counts —
//! a unit replacement if counts are at their bounds").
//!
//! `tests/trees/serving-laws` (laid over the worked catalogue) splits prompts
//! (`readers`) from answers (`writers`) with pd-split@2, whose `decided:`
//! tunes `replicas.ratio` by `follow-ratio`. When the answer pool is starved —
//! its signal three times its line — the count lane grows `writers` by its
//! law, `readers` follows the ratio it held, each move inside the pool's own
//! step limit and bounds, and the ratio and the device ceiling hold. When
//! `writers` is already at its `at-most`, the law's ask past it is named as
//! a unit-replacement proposal, and the count stays at the bound.
//!
//! Mutation, measured: make `follow-ratio` hold instead of carrying the
//! ratio (`kernel::follow` asks for the value now) and
//! `a_starved_answer_pool_grows_and_the_prompt_pool_follows` fails; never
//! name the `UnitProposal` of stage 3 and
//! `at_its_bound_a_unit_replacement_is_named` fails (1 of 3 each).

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;

use pact_control::laws::count_lane::{self, CountOutcome};
use pact_control::observed::MetricSample;

fn metric(name: &str, value: f64) -> MetricSample {
    MetricSample {
        name: name.to_string(),
        statistic: "mean".to_string(),
        over: Some("1m".to_string()),
        value: Some(value),
        samples: 600,
        ..MetricSample::default()
    }
}

/// chat-laws running `readers` and `writers` members, the answer pool's
/// signal at three times its line, the prompt pool's signal with no line (it
/// follows the ratio).
fn decide(readers: i64, writers: i64) -> CountOutcome {
    let root = support::overlay("serving-laws", &[]);
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, lock) = support::compile(&c, "chat-laws");
    let mut observed = support::running(&rd, &lock, &[("gpu-80g", 64, 64)]);
    for u in &mut observed.slice.units {
        let n = if u.pool.as_deref() == Some("readers") { readers } else { writers };
        (u.replicas, u.ready) = (Some(n), Some(n));
    }
    observed.metrics = vec![metric("running-requests", 30.0), metric("queue-depth", 12.0)];
    let lines = BTreeMap::from([("running-requests".to_string(), 10.0)]);
    let read = count_lane::read(&c.catalogue(), &rd, &observed, &BTreeMap::new(), &lines);
    count_lane::decide(&read.inputs, &read.extras, &read.joint, &read.order)
}

fn value(out: &CountOutcome, pool: &str) -> i64 {
    out.decisions.iter().find(|d| d.pool == pool).map(|d| d.value).expect("a decision")
}

#[test]
fn a_starved_answer_pool_grows_and_the_prompt_pool_follows() {
    let out = decide(2, 4);
    // writers: three serve (one of four is kept warm), three times the line
    // asks nine, and the one kept warm sits on top.
    assert_eq!(value(&out, "writers"), 10, "{out:#?}");
    // readers: 2 to 4 carried to 10 is 5, and it grows by at most two.
    assert_eq!(value(&out, "readers"), 4, "{out:#?}");
    let readers = out.decisions.iter().find(|d| d.pool == "readers").unwrap();
    assert_eq!(readers.clamped_by.as_deref(), Some("grows-by-at-most"), "{readers:?}");
    assert!(readers.why.contains("`follow-ratio`"), "{readers:?}");
    assert!(out.proposals.is_empty(), "{out:#?}");
    // Every bound holds.
    for d in &out.decisions {
        let (lo, hi) = if d.pool == "readers" { (1, 8) } else { (2, 16) };
        assert!((lo..=hi).contains(&d.value), "{d:?}");
    }
    let r = value(&out, "readers") as f64 / value(&out, "writers") as f64;
    assert!((0.25..=4.0).contains(&r));
    assert!((value(&out, "readers") + value(&out, "writers")) * 2 <= 48, "the device ceiling");
}

#[test]
fn at_its_bound_a_unit_replacement_is_named() {
    let out = decide(4, 16);
    assert_eq!(value(&out, "writers"), 16, "{out:#?}");
    let writers = out.decisions.iter().find(|d| d.pool == "writers").unwrap();
    assert_eq!(writers.clamped_by.as_deref(), Some("at-most"), "{writers:?}");
    assert_eq!(out.proposals.len(), 1, "{out:#?}");
    let p = &out.proposals[0];
    assert_eq!((p.pool.as_str(), p.at_most), ("writers", 16));
    assert_eq!(p.wants, 46, "fifteen serve at three times the line, and one is kept warm");
    assert!(p.says.contains("a unit replacement is proposed"), "{p:?}");
    assert!(out.events.iter().any(|e| e.what == "unit-replacement"));
    assert_eq!(value(&out, "readers"), 4, "readers keeps its ratio to a writers that did not move");
}

#[test]
fn the_same_state_decides_the_same_counts() {
    assert_eq!(decide(2, 4).to_json(), decide(2, 4).to_json());
}
