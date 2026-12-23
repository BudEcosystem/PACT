//! `tests/conformance/traces.json`, read back through the strict reader of
//! `demand::trace`: what the ports write as one run of an eval trace is what
//! `pact demand --traces` takes.
//!
//! Every answer that is a run is read whole and holds the figures of its
//! `calls`. Every answer that is `null` is a run with a call nobody counted,
//! and a step without its tokens does not read, or one with a call that carried
//! part of a picture, which does not read either. The refusals at the end are each an accepted run of
//! the fixture with one thing changed.
//!
//! Mutation, measured: see each test.

use std::path::Path;

use pact_control::demand::trace::TRACE_DOES_NOT_READ;
use pact_control::demand::{Trace, read_trace};
use serde_json::{Value, json};

fn cases() -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/traces.json");
    let held: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    held["cases"].as_array().unwrap().clone()
}

fn whole(runs: &[Value]) -> Value {
    json!({"trace-version": 1, "workspace": "w", "runs": runs})
}

fn read(trace: &Value) -> Result<Trace, String> {
    read_trace(&trace.to_string(), "t.json").map_err(|d| {
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].rule, TRACE_DOES_NOT_READ);
        d[0].message.clone()
    })
}

/// The run the case of this name answers with.
fn run_named(name: &str) -> Value {
    let case = cases().into_iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no case '{name}'"));
    assert!(!case["expect"].is_null(), "{name}");
    case["expect"].clone()
}

/// Mutation, measured: an answer of the fixture whose `prefix-tokens` is the
/// provider's figure and not held at the prompt fails this, and so does one
/// whose times go backwards.
#[test]
fn every_run_the_ports_write_is_read() {
    let mut read_back = 0;
    for case in cases() {
        let run = &case["expect"];
        if run.is_null() {
            continue;
        }
        let name = case["name"].as_str().unwrap();
        let t = read(&whole(std::slice::from_ref(run))).unwrap_or_else(|why| panic!("{name}: {why}"));
        let calls = case["case"]["calls"].as_array().unwrap();
        let steps = &t.runs[0].steps;
        assert_eq!(steps.len(), calls.len(), "{name}");
        assert_eq!(t.runs[0].case, case["case"]["case"].as_str().unwrap(), "{name}");
        assert_eq!(t.runs[0].agent, case["case"]["agent"].as_str().unwrap(), "{name}");
        for (n, (step, call)) in steps.iter().zip(calls).enumerate() {
            let said = &call["counted"];
            assert_eq!(step.step as usize, n + 1, "{name}");
            assert_eq!(Some(step.prompt_tokens), said["prompt"].as_u64(), "{name}");
            assert_eq!(Some(step.completion_tokens), said["completion"].as_u64(), "{name}");
            // Said by the provider, and only then; a prefix is part of the prompt.
            assert_eq!(step.prefix_tokens, said["cache-read"].as_u64().map(|c| c.min(step.prompt_tokens)), "{name}");
            let counted = |what: &str| {
                let listed = said["counts"].as_array().unwrap().iter().any(|c| c == what);
                said["quantities"][what].as_f64().or(listed.then_some(0.0))
            };
            assert_eq!(step.images.map(|i| i as f64), counted("images"), "{name}");
            assert_eq!(step.audio_seconds, counted("audio-seconds"), "{name}");
        }
        read_back += 1;
    }
    assert!(read_back >= 10, "{read_back} runs read");
}

/// The format has no word for "nobody counted this": a step without its
/// tokens, or with `null` for them, does not read. That is why a run holding
/// one has no trace, rather than one with a figure missing.
///
/// Mutation, measured: giving `prompt_tokens` a serde default in `TraceStep`
/// reads a step that leaves it out, and fails this.
#[test]
fn a_call_nobody_counted_cannot_be_written() {
    let mut uncounted = 0;
    for case in cases() {
        let calls = case["case"]["calls"].as_array().unwrap();
        let missing = calls.iter().any(|c| c["counted"].is_null());
        let parts = calls.iter().any(|c| c["counted"]["quantities"]["images"].as_f64().is_some_and(|n| n.fract() != 0.0));
        assert_eq!(case["expect"].is_null(), missing || parts, "{}: a run is left out for this and nothing else", case["name"]);
        if !missing {
            continue;
        }
        for unsaid in ["prompt-tokens", "completion-tokens"] {
            let mut step = json!({"step": 1, "prompt-tokens": 1, "completion-tokens": 1, "started-at-ms": 0, "ended-at-ms": 1});
            step[unsaid] = Value::Null;
            let run = |step: &Value| json!({"case": case["case"]["case"], "agent": case["case"]["agent"], "steps": [step]});
            assert!(read(&whole(&[run(&step)])).is_err(), "{unsaid} as null");
            step.as_object_mut().unwrap().remove(unsaid);
            assert!(read(&whole(&[run(&step)])).is_err(), "{unsaid} left out");
        }
        uncounted += 1;
    }
    assert!(uncounted >= 2, "{uncounted} runs with a call nobody counted");
}

/// Two cases of one agent are two runs, kept in case order; the same case
/// twice is refused.
#[test]
fn two_cases_of_one_agent_are_two_runs_and_one_case_twice_is_not() {
    let mut a = run_named("half a millisecond rounds up");
    let mut b = run_named("a clock that does not move");
    a["case"] = json!("02");
    b["case"] = json!("01");
    let t = read(&whole(&[a.clone(), b.clone()])).unwrap();
    assert_eq!(t.runs.iter().map(|r| (r.case.as_str(), r.steps.len())).collect::<Vec<_>>(), [("01", 2), ("02", 1)]);
    b["case"] = json!("02");
    assert!(read(&whole(&[a, b])).unwrap_err().contains("run twice"));
}

/// What a port must hold to, each by one thing changed in a run that reads.
///
/// Mutation, measured: dropping the check of `read_trace` that a line names
/// reads that line's trace, and fails this.
#[test]
fn a_run_no_port_may_write_is_refused() {
    let steps = run_named("a clock that goes backwards holds a step at the end of the one before");
    let prefix = run_named("a cache read above the prompt is the whole prompt");
    let sound = run_named("a length of sound keeps its fraction");
    let refusals = [
        // The provider's own figure, unheld.
        (&prefix, 0, "prefix-tokens", json!(130), "a prefix is part of the prompt"),
        // The clock's own reading, unheld.
        (&steps, 1, "started-at-ms", json!(1000), "starts before step 1 ends"),
        (&steps, 1, "ended-at-ms", json!(1500), "before it starts"),
        (&steps, 2, "step", json!(2), "has step 2 twice"),
        (&sound, 0, "audio-seconds", json!(-1.0), "no length of audio"),
        // A picture is whole, a time is whole and never before the first call,
        // and a step says nothing of a machine or a cache write.
        (&steps, 0, "images", json!(1.5), "does not read"),
        (&steps, 0, "started-at-ms", json!(0.5), "does not read"),
        (&steps, 0, "started-at-ms", json!(-1), "does not read"),
        (&steps, 0, "cache-write", json!(3), "does not read"),
    ];
    for (run, at, key, value, says) in refusals {
        assert!(read(&whole(std::slice::from_ref(run))).is_ok());
        let mut changed = run.clone();
        changed["steps"][at][key] = value;
        let why = read(&whole(&[changed])).expect_err(key);
        assert!(why.contains(says), "{key}: {why}");
    }
}
