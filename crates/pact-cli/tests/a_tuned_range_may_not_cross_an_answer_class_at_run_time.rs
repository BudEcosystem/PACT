//! **A tuned value never crosses an answer class while serving** (docs/102
//! §6.1 C9, §10 "a tuned value would cross an answer class", §15 test 11 —
//! its run-time half; the static half is the checker's
//! `serving/a-tuned-range-that-changes-answers`).
//!
//! The tuner lane steers `spec.drafts-per-round` by the acceptance rate. The
//! class each value gives is read by the checker's own derivation
//! (`answers::class_of`) on the deployment with that value written in — so
//! the engine's `lossy-values: ["8"]` is read one way, at check time and at
//! run time. However hard the signal pushes, the tuner never chooses a value
//! whose class is worse than the one the revision gives now: it cuts the
//! step short of it, or holds.
//!
//! Two cases: a range that would reach the lossy value (what the static
//! rule refuses, here given to the tuner directly), and the engine record
//! moved under a running revision so that a value inside the checked range
//! became lossy — which no static check of the revision saw.
//!
//! Mutation (docs/102 test 11: "let C9 tune `drafts-per-round` into relaxed
//! acceptance"), measured: drop the `worse(..)` cut in
//! `laws::tuner_lane::tune_with` and both
//! `the_tuner_stops_short_of_the_value_that_changes_answers` and
//! `a_record_moved_under_the_revision_holds_the_value` fail.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use camino::Utf8PathBuf;
use pact_control::laws::tuner_lane::{self, Steer};
use pact_control::laws::{Law, TuneInput};
use pact_control::observed::MetricSample;

const PATH: &str = "pools.writers.settings.spec.drafts-per-round";
const ENGINE: &str = "engines/token-engine.yaml";

/// `tests/trees/serving-answers`, copied, with `(file, from, to)` edits.
fn answers_tree(edits: &[(&str, &str, &str)]) -> Utf8PathBuf {
    let dir = support::fresh("tuned-class");
    support::copy_tree(&support::repo().join("tests/trees/serving-answers"), &dir);
    for (file, from, to) in edits {
        let p = dir.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    Utf8PathBuf::from_path_buf(dir).unwrap()
}

fn acceptance(share: f64) -> Vec<MetricSample> {
    vec![MetricSample {
        name: "acceptance-rate".to_string(),
        statistic: "share".to_string(),
        over: Some("5m".to_string()),
        value: Some(share),
        samples: 2000,
        ..MetricSample::default()
    }]
}

fn classes(root: &Utf8PathBuf, within: (f64, f64)) -> Vec<(f64, String)> {
    let c = support::checked(root);
    let m = support::merged(&c, "drafting");
    tuner_lane::classes_at(&c.catalogue(), &m, PATH, within)
}

#[test]
fn the_class_of_each_value_is_the_checkers() {
    let root = answers_tree(&[]);
    let classes = classes(&root, (1.0, 8.0));
    assert_eq!(classes, vec![(1.0, "verified".to_string()), (8.0, "approximate".to_string())]);
}

#[test]
fn the_tuner_stops_short_of_the_value_that_changes_answers() {
    let root = answers_tree(&[]);
    let classes = classes(&root, (1.0, 8.0));
    let steer = Steer { line: 0.7, step: Some(2.0), ..Steer::default() };
    for current in [5.0, 6.0, 7.0] {
        let input = TuneInput {
            path: PATH.to_string(),
            law: Law::StepBounded,
            within: (1.0, 8.0),
            current,
            metrics: acceptance(0.95),
            classes_at: classes.clone(),
        };
        let class_now = tuner_lane::class_at(&classes, current).unwrap().to_string();
        assert_eq!(class_now, "verified");
        let d = tuner_lane::tune_with(&input, &class_now, Some(&steer));
        assert!(d.value <= 7.0, "{current} → {d:?}");
        assert!(d.value >= current, "never down on a rising signal: {d:?}");
        if current + 2.0 >= 8.0 {
            assert_eq!(d.clamped_by.as_deref(), Some("answer-class verified"), "{d:?}");
            assert!(d.why.contains("`approximate`"), "{d:?}");
        }
    }
}

#[test]
fn a_record_moved_under_the_revision_holds_the_value() {
    // The revision was checked against `lossy-values: ["8"]` with
    // `within: [1, 4]`; the record now says 4 changes answers.
    let root = answers_tree(&[(ENGINE, "lossy-values: [\"8\"]", "lossy-values: [\"4\"]")]);
    let classes = classes(&root, (1.0, 4.0));
    assert_eq!(classes, vec![(1.0, "verified".to_string()), (4.0, "approximate".to_string())]);
    let input = TuneInput {
        path: PATH.to_string(),
        law: Law::StepBounded,
        within: (1.0, 4.0),
        current: 3.0,
        metrics: acceptance(0.95),
        classes_at: classes,
    };
    let d = tuner_lane::tune_with(&input, "verified", Some(&Steer { line: 0.7, step: None, ..Steer::default() }));
    assert_eq!(d.value, 3.0, "{d:?}");
    assert!(d.why.contains("held at 3"), "{d:?}");
}
