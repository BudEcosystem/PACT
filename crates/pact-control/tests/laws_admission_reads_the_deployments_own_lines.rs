//! **What a deployment writes about shedding reaches the gate** (docs/101
//! §4.11i, docs/102 §17.12). `laws::admit` decided on a condition its caller
//! built by hand, and nothing built one from `route.admits.sheds-when`: the
//! line could be written, checked and never decide anything.
//!
//! Read off `tests/trees/serving-laws`, compiled as `pact` compiles it.

use pact_control::change::Comparator;
use pact_control::laws::{Admission, Shedding, admit_to, sheds};
use pact_control::observed::MetricSample;
use pact_loader::serving::resolved::ResolvedDeployment;

mod support;

const FILE: &str = "deployments/chat-laws/deployment.yaml";
const LINE: &str = "sheds-when: {statistic: percentile, at: p95, over: 1m, more-than: 2s}";

fn deployment(changes: &[(&str, &str, &str)]) -> ResolvedDeployment {
    let root = support::overlay("serving-laws", changes);
    support::compile(&support::checked(&root), "chat-laws").0
}

fn reads(name: &str, value: f64) -> Vec<MetricSample> {
    vec![MetricSample {
        name: name.to_string(),
        statistic: "percentile".to_string(),
        at: Some("p95".to_string()),
        over: Some("1m".to_string()),
        value: Some(value),
        samples: 200,
        ..MetricSample::default()
    }]
}

/// Mutation, measured: reading `sheds-when` under another path answers `None`
/// and the first assertion fails; dropping `sheds-first` fails the shed.
#[test]
fn a_deployments_sheds_when_turns_callers_away_in_its_own_order() {
    let rd = deployment(&[(FILE, LINE, &format!("{LINE}\n    sheds-first: [batch, free-tier]"))]);
    let read = sheds(&rd, "queue-wait").expect("the deployment writes `sheds-when:`");
    assert_eq!(read.when.comparator, Comparator::MoreThan(2.0), "2s, in seconds");
    assert_eq!(
        (read.when.statistic.as_str(), read.when.at.as_deref(), read.when.over.as_deref()),
        ("percentile", Some("p95"), Some("1m"))
    );
    let busy = admit_to(&rd, "queue-wait", &reads("queue-wait", 2.5));
    assert_eq!(busy.admission, Admission::Shed { first: vec!["batch".into(), "free-tier".into()] }, "{}", busy.why);
    let calm = admit_to(&rd, "queue-wait", &reads("queue-wait", 1.9));
    assert_eq!(calm.admission, Admission::Admit, "{}", calm.why);
}

/// Mutation, measured: not turning the comparison round for `kept: yes` sheds
/// at 0.4s, inside the promise, and admits at 1.4s, outside it.
#[test]
fn a_kept_line_sheds_when_the_promise_is_broken_and_not_when_it_is_kept() {
    let rd = deployment(&[(FILE, LINE, "sheds-when: {statistic: percentile, at: p95, over: 1m, kept: yes}")]);
    let word = "first-reply-within";
    assert_eq!(admit_to(&rd, word, &reads(word, 0.4)).admission, Admission::Admit);
    assert_eq!(admit_to(&rd, word, &reads(word, 1.4)).admission, Admission::Shed { first: Vec::new() });
}

#[test]
fn a_deployment_that_says_nothing_of_shedding_turns_nobody_away() {
    let rd = deployment(&[(FILE, LINE, "queued-at-most: 40")]);
    assert_eq!(sheds(&rd, "queue-wait"), None::<Shedding>);
    let said = admit_to(&rd, "queue-wait", &reads("queue-wait", 900.0));
    assert_eq!(said.admission, Admission::Admit);
    assert!(said.why.contains("writes no `sheds-when:`"), "{}", said.why);
}
