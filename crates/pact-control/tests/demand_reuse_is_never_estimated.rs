//! `reuse.shared-prefix-tokens` is read from the trace's `prefix-tokens` —
//! the least any step repeats — and is `unknown` when a step does not say
//! it: never estimated from characters, never guessed from the rest
//! (docs/101 §5.1). Totals with reuse take off only what a step says it
//! repeats.

use camino::Utf8Path;
use pact_control::demand::derive::derive_all;
use pact_control::demand::read_trace;

fn workspace() -> pact_doc::Node {
    pact_doc::parse_yaml("name: w\nagents:\n  a: {}\n", Utf8Path::new("w.yaml")).unwrap()
}

fn step(n: u32, prefix: Option<u64>) -> String {
    let p = prefix.map(|p| format!(r#", "prefix-tokens": {p}"#)).unwrap_or_default();
    let start = u64::from(n) * 10_000;
    format!(r#"{{"step": {n}, "prompt-tokens": 5000, "completion-tokens": 100{p}, "started-at-ms": {start}, "ended-at-ms": {}}}"#, start + 1000)
}

fn derive(steps: &[String]) -> pact_control::demand::derive::Derived {
    let text = format!(
        r#"{{"trace-version": 1, "workspace": "w", "runs": [{{"case": "c", "agent": "a", "steps": [{}]}}]}}"#,
        steps.join(", ")
    );
    let t = read_trace(&text, "t.json").unwrap_or_else(|d| panic!("{d:?}"));
    derive_all(&workspace(), Some(&t), None).unwrap().remove(0)
}

/// Mutation, measured: taking the reuse over the steps that say it when
/// some do not (an estimate for the rest) fails this; so does leaving the
/// repeated prefix in the total "with reuse".
#[test]
fn reuse_is_unknown_unless_every_step_says_it() {
    let none = derive(&[step(1, None), step(2, None)]);
    assert!(none.demand.reuse.is_none());
    assert!(none.unknown.get("reuse").unwrap().contains("2 of 2 steps"));
    assert_eq!(none.demand.totals.input_with_reuse, none.demand.totals.input_without_reuse, "nothing said, nothing taken off");

    let some = derive(&[step(1, Some(3000)), step(2, None)]);
    assert!(some.demand.reuse.is_none(), "one step's figure is not the other's");
    assert!(some.unknown.get("reuse").unwrap().contains("1 of 2 steps"));

    let all = derive(&[step(1, Some(3380)), step(2, Some(4100)), step(3, Some(3500))]);
    let r = all.demand.reuse.expect("every step says it");
    assert_eq!((r.at_least, r.typical, r.at_most), (3380.0, 3500.0, 4100.0));
    assert!(!all.unknown.contains_key("reuse"));
    assert_eq!(all.demand.totals.input_with_reuse, 15000 - 3380 - 4100 - 3500);
}

/// Mutation, measured: writing nothing (an empty reason) for a measured
/// line with no trace fails this.
#[test]
fn without_a_trace_every_measured_line_says_so() {
    let d = derive_all(&workspace(), None, None).unwrap().remove(0);
    for line in ["requests", "turns", "reuse", "totals"] {
        assert_eq!(d.unknown.get(line).map(String::as_str), Some("no trace"), "{line}");
    }
    assert!(d.demand.requests.is_empty() && d.demand.turns.is_none() && d.demand.reuse.is_none());
    assert_eq!(d.demand.totals.input_without_reuse, 0);
}
