//! A demand's request sizes, turns, gap and totals are read from the eval
//! trace (docs/101 §5.1, §4.11d), as spreads of values the trace holds:
//! `at-least` the smallest, `typical` the median, `p95` the nearest-rank
//! 95th percentile, `at-most` the largest. `turns.gap` is the **p95** gap;
//! the mean is kept only for printing. Totals follow docs/26 §6: every
//! prompt token without reuse, and less each step's repeated prefix with it.

use camino::Utf8PathBuf;
use pact_control::demand::derive::{UNPINNED, derive_all};
use pact_control::demand::{Trace, read_trace};
use pact_doc::Node;

fn repo() -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `examples/refund-desk`, loaded as `pact` loads a tree.
fn refund_desk() -> Node {
    let root = repo().join("examples/refund-desk");
    let mut d = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(root.clone()).load(&root, &mut d).expect("the refund desk loads");
    assert!(!d.has_errors(), "{}", d.render());
    node
}

/// The fixture trace: six runs of the refund desk's six cases.
fn fixture() -> Trace {
    let file = repo().join("tests/trees/serving-demand/refund-desk-run.json");
    read_trace(&std::fs::read_to_string(&file).unwrap(), file.as_str()).unwrap_or_else(|d| panic!("{d:?}"))
}

/// A trace of one agent `a` of a workspace `w`, steps given as
/// `(prompt, completion, started-at-ms, ended-at-ms)`.
fn trace(runs: &[&[(u64, u64, u64, u64)]]) -> Trace {
    let runs: Vec<String> = runs
        .iter()
        .enumerate()
        .map(|(i, steps)| {
            let steps: Vec<String> = steps
                .iter()
                .enumerate()
                .map(|(k, (p, c, s, e))| {
                    format!(
                        r#"{{"step": {}, "prompt-tokens": {p}, "completion-tokens": {c}, "started-at-ms": {s}, "ended-at-ms": {e}}}"#,
                        k + 1
                    )
                })
                .collect();
            format!(r#"{{"case": "c{i}", "agent": "a", "steps": [{}]}}"#, steps.join(", "))
        })
        .collect();
    let text = format!(r#"{{"trace-version": 1, "workspace": "w", "runs": [{}]}}"#, runs.join(", "));
    read_trace(&text, "t.json").unwrap_or_else(|d| panic!("{d:?}"))
}

fn workspace() -> Node {
    pact_doc::parse_yaml("name: w\nagents:\n  a:\n    limits: {steps-at-most: 12}\n", camino::Utf8Path::new("w.yaml")).unwrap()
}

/// Mutation, measured: reading `completion-tokens` as the tokens in fails
/// this. The spread's own readings are held by `demand::spread`'s unit
/// tests, where averaging the two middle values for `typical`, or taking the
/// p95 at index ⌊0.95·n⌋, each fails `every_figure_is_a_value_that_was_measured`.
#[test]
fn request_sizes_are_spreads_of_measured_values() {
    let t = trace(&[&[(100, 10, 0, 1000), (200, 20, 3000, 4000), (300, 30, 6000, 7000)], &[(400, 40, 0, 1000), (500, 50, 9000, 9500), (600, 60, 20000, 21000)]]);
    let d = derive_all(&workspace(), Some(&t), None).unwrap();
    assert_eq!(d.len(), 1);
    let shape = &d[0].demand.requests[0];
    assert_eq!(shape.share, 1.0);
    let i = shape.input;
    assert_eq!((i.at_least, i.typical, i.p95, i.at_most, i.samples), (100.0, 300.0, 600.0, 600.0, 6));
    let o = shape.output;
    assert_eq!((o.at_least, o.typical, o.at_most), (10.0, 30.0, 60.0));
    assert!(shape.images.is_none() && shape.audio_seconds.is_none(), "no step sent any");
    assert_eq!(d[0].demand.model, UNPINNED);
    assert_eq!(d[0].demand.volume, "the host's");
}

/// Mutation, measured: measuring a gap from one step's `started-at-ms` to
/// the next's fails this; so does counting every step of the trace as one
/// session's (`per-session`).
#[test]
fn the_gap_is_the_p95_and_the_mean_is_only_printed() {
    let d = derive_all(&refund_desk(), Some(&fixture()), Some("refund-desk")).unwrap();
    assert_eq!(d.len(), 1);
    let turns = d[0].demand.turns.as_ref().expect("turns are measured");
    let gap = turns.gap_seconds;
    assert_eq!((gap.p95, gap.at_most, gap.samples), (45.0, 48.0, 40));
    let mean = d[0].gap_mean_seconds.unwrap();
    assert!((mean - 15.025).abs() < 1e-9, "{mean}");
    assert!(mean < 30.0 && gap.p95 > 30.0, "the fixture's point: a 30s cache holds on the mean and not on the p95");
    let s = turns.per_session;
    assert_eq!((s.at_least, s.typical, s.at_most, s.samples), (4.0, 7.0, 12.0, 6));
    assert_eq!(d[0].steps_at_most, Some(12));
    assert_eq!(d[0].runs, 6);
}

/// Mutation, measured: leaving the repeated prefix in the total "with
/// reuse" fails this.
#[test]
fn totals_are_both_bounds_of_docs_26() {
    let d = derive_all(&refund_desk(), Some(&fixture()), Some("refund-desk")).unwrap();
    let t = fixture();
    let steps: Vec<_> = t.runs.iter().flat_map(|r| r.steps.iter()).collect();
    let without: u64 = steps.iter().map(|s| s.prompt_tokens).sum();
    assert_eq!(d[0].demand.totals.input_without_reuse, without);
    assert_eq!(d[0].demand.totals.input_with_reuse, without - 3380 * steps.len() as u64);
    let images = d[0].demand.requests[0].images.expect("three cases send photos");
    assert_eq!((images.at_least, images.at_most), (0.0, 2.0));
}

/// Mutation, measured: measuring a team member from every run of the trace
/// (not only its own) fails this.
#[test]
fn each_agent_is_its_own_demand_named_by_agent() {
    let d = derive_all(&refund_desk(), Some(&fixture()), None).unwrap();
    let names: Vec<_> = d.iter().map(|x| x.demand.agent.clone().unwrap()).collect();
    assert_eq!(names, ["fraud-checker", "policy-checker", "refund-desk"]);
    assert!(d[0].demand.requests.is_empty());
    assert_eq!(d[0].unknown.get("requests").map(String::as_str), Some("the trace has no run of 'fraud-checker'"));
}

/// Mutation, measured: dropping the workspace check fails this; so does
/// dropping the check that `--agent` names one of the workspace's agents.
#[test]
fn a_trace_of_another_workspace_or_agent_is_refused() {
    let t = trace(&[&[(1, 1, 0, 1)]]);
    let other = pact_doc::parse_yaml("name: v\nagents:\n  a: {}\n", camino::Utf8Path::new("v.yaml")).unwrap();
    let r = derive_all(&other, Some(&t), None).unwrap_err();
    assert_eq!(r[0].rule, "demand/a-trace-of-another-workspace");
    let r = derive_all(&workspace(), Some(&t), Some("b")).unwrap_err();
    assert_eq!(r[0].rule, "demand/no-such-agent");
}
