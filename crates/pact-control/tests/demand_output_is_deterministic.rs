//! A demand, its JSON and the `expects.yaml` it writes depend only on the
//! workspace and the trace — never on the order a trace lists its runs and
//! steps, nor on anything outside them (no clock, no environment). Every
//! list is sorted by a stated key.

use camino::{Utf8Path, Utf8PathBuf};
use pact_control::demand::derive::derive_all;
use pact_control::demand::{expects, read_trace};

fn repo() -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn refund_desk() -> pact_doc::Node {
    let ws = repo().join("examples/refund-desk");
    let mut d = pact_diag::Diagnostics::new();
    pact_loader::Loader::new(ws.clone()).load(&ws, &mut d).unwrap()
}

/// The fixture trace with its runs, and each run's steps, written in reverse.
fn reversed(text: &str) -> String {
    let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
    let runs = v["runs"].as_array_mut().unwrap();
    runs.reverse();
    for r in runs {
        r["steps"].as_array_mut().unwrap().reverse();
    }
    v.to_string()
}

/// Mutation, measured: not putting a run's steps in step order when the
/// trace is read (`trace.rs`) fails this.
#[test]
fn the_same_trace_in_any_order_is_the_same_demand() {
    let file = repo().join("tests/trees/serving-demand/refund-desk-run.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let a = read_trace(&text, "a.json").unwrap();
    let b = read_trace(&reversed(&text), "b.json").unwrap();
    let ws = refund_desk();
    let da = derive_all(&ws, Some(&a), None).unwrap();
    let db = derive_all(&ws, Some(&b), None).unwrap();
    let ja: Vec<String> = da.iter().map(|d| serde_json::to_string(&d.demand.to_json()).unwrap()).collect();
    let jb: Vec<String> = db.iter().map(|d| serde_json::to_string(&d.demand.to_json()).unwrap()).collect();
    assert_eq!(ja, jb);
    let ea = expects::yaml(&da[2].demand, Some("sha256:x"), None);
    let eb = expects::yaml(&db[2].demand, Some("sha256:x"), None);
    assert_eq!(ea, eb);
}

/// The file `--into` writes, for the fixture, in full: reviewed, small.
///
/// Mutation, measured: writing the median gap instead of the p95 fails
/// this; so does writing an `arrivals:` rate when the host wrote none, and
/// dropping the host's `arrivals:`.
#[test]
fn expects_yaml_writes_requests_and_turns_and_keeps_the_hosts_arrivals() {
    let file = repo().join("tests/trees/serving-demand/refund-desk-run.json");
    let t = read_trace(&std::fs::read_to_string(&file).unwrap(), file.as_str()).unwrap();
    let d = derive_all(&refund_desk(), Some(&t), Some("refund-desk")).unwrap().remove(0).demand;
    let written = expects::yaml(&d, Some("sha256:abc"), None);
    assert_eq!(
        written,
        "# Written by `pact demand` from refund-desk@sha256:abc and 6 runs.\n\
         # The demand of the agent 'refund-desk', on the model PACT picks for it by `needs:`.\n\
         # `requests:` and `turns:` are read from the trace and written again on every run;\n\
         # `arrivals:` is the host's, and is kept as it was written.\n\
         # arrivals: the host's to write — how often requests arrive is in neither the tree nor the trace.\n\
         requests:\n  - share: 1\n    in:\n      text-tokens: {at-least: 4120, typical: 6804, p95: 11732, at-most: 13146}\n      \
         images: {at-least: 0, typical: 0, p95: 1, at-most: 2}\n    out:\n      text-tokens: {at-least: 150, typical: 270, p95: 420, at-most: 420}\n    \
         reuse:\n      shared-prefix-tokens: {at-least: 3380, typical: 3380, p95: 3380, at-most: 3380}\n\
         turns:\n  per-session: \"4-12\"\n  gap: 45s\n"
    );
    let host = pact_doc::parse_yaml("arrivals: {per-second: 20, pattern: poisson}\n", Utf8Path::new("expects.yaml")).unwrap();
    let kept = expects::yaml(&d, Some("sha256:abc"), host.get("arrivals"));
    assert!(kept.contains("\narrivals: {per-second: 20, pattern: poisson}\n"), "{kept}");
    assert!(!kept.contains("# arrivals:"));
}
