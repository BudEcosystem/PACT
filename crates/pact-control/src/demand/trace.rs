//! **The eval trace** `pact demand --traces` reads (docs/101 §5.1): what one
//! run of a workspace's eval suite asked of its model, step by step. A trace
//! names no machine.
//!
//! Owner: the foundation wrote the format and its strict reader; slice S1
//! owns this file afterwards.
//!
//! # The format (`trace-version: 1`)
//!
//! JSON or YAML, decoded strictly: every key kebab-case, a key the format
//! does not know refused. A trace that does not read is one diagnostic,
//! `cli/a-trace-that-does-not-read`, naming what is wrong.
//!
//! ```json
//! {"trace-version": 1, "workspace": "refund-desk",
//!  "runs": [{"case": "01-clear-approve", "agent": "refund-desk",
//!            "steps": [{"step": 1, "prompt-tokens": 4120, "completion-tokens": 310, "prefix-tokens": 3380,
//!                       "images": 1, "started-at-ms": 0, "ended-at-ms": 2100},
//!                      {"step": 2, "prompt-tokens": 4890, "completion-tokens": 260, "prefix-tokens": 3380,
//!                       "started-at-ms": 41000, "ended-at-ms": 42900}]}]}
//! ```
//!
//! The gap between two steps of a run is `started-at-ms` of the later minus
//! `ended-at-ms` of the earlier. Runs are kept in case order and steps in
//! step order, however they were written.
//!
//! A trace that cannot be what one run asked of a model is refused: a step
//! whose `prefix-tokens` is more than its `prompt-tokens`, one that ends
//! before it starts, a step number twice in a run, a case run twice by one
//! agent, `audio-seconds` below zero or not a number, a count above
//! 2^53 (the largest every figure derived from it holds exactly), or a sum of
//! prompt or completion tokens over the whole trace above that.

use pact_diag::{Diagnostic, Span};
use serde::Deserialize;

/// The version of the trace format this build reads.
pub const TRACE_VERSION: u32 = 1;

/// The rule a trace that does not read is refused under.
pub const TRACE_DOES_NOT_READ: &str = "cli/a-trace-that-does-not-read";

/// The most any count of a trace may say, and the most its prompt (or
/// completion) tokens may come to in all: 2^53, so every figure derived from
/// it (a mean, a spread, a total) holds it exactly.
pub const MOST: u64 = 1 << 53;

/// One eval trace.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Trace {
    pub trace_version: u32,
    pub workspace: String,
    pub runs: Vec<TraceRun>,
}

/// One case of the suite, run once.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct TraceRun {
    pub case: String,
    pub agent: String,
    pub steps: Vec<TraceStep>,
}

/// One call to the model.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct TraceStep {
    pub step: u32,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// How many tokens at the start repeat the step before.
    #[serde(default)]
    pub prefix_tokens: Option<u64>,
    #[serde(default)]
    pub images: Option<u64>,
    #[serde(default)]
    pub audio_seconds: Option<f64>,
    pub started_at_ms: u64,
    pub ended_at_ms: u64,
}

/// Read a trace from `text`, the contents of `file` (JSON or YAML), strictly.
pub fn read_trace(text: &str, file: &str) -> Result<Trace, Vec<Diagnostic>> {
    let fix = "Write it in the trace format `pact_control::demand::trace` describes: `trace-version: 1`, \
               `workspace`, `runs` of `case`, `agent` and `steps`, kebab-case keys, nothing else.";
    let refuse = |what: String| vec![Diagnostic::error(TRACE_DOES_NOT_READ, Span::whole_file(file), what, fix.to_string())];
    // A trace that is not JSON or YAML at all is the same one refusal, with
    // the reader's words and place.
    let value = crate::observed::as_json(text, file).map_err(|ds| {
        let first = ds.into_iter().next();
        let (span, said) = first.map_or_else(
            || (Span::whole_file(file), "it is neither JSON nor YAML".to_string()),
            |d| (d.span.clone(), d.message.trim_end_matches('.').to_string()),
        );
        vec![Diagnostic::error(
            TRACE_DOES_NOT_READ,
            span,
            format!("The trace in '{file}' does not read: {said}."),
            fix.to_string(),
        )]
    })?;
    let mut t: Trace = serde_json::from_value(value).map_err(|e| refuse(format!("The trace in '{file}' does not read: {e}.")))?;
    if t.trace_version != TRACE_VERSION {
        return Err(refuse(format!(
            "The trace in '{file}' is trace-version {}, and this `pact` reads trace-version {TRACE_VERSION}.",
            t.trace_version
        )));
    }
    let (mut prompt, mut completion): (u64, u64) = (0, 0);
    let mut seen_runs = std::collections::BTreeSet::new();
    for run in &mut t.runs {
        if !seen_runs.insert((run.case.clone(), run.agent.clone())) {
            return Err(refuse(format!(
                "In the trace in '{file}', case '{}' is run twice by agent '{}': one run of the suite runs each case once.",
                run.case, run.agent
            )));
        }
        for s in &run.steps {
            let at = format!("step {} of case '{}'", s.step, run.case);
            let counts = [
                ("prompt-tokens", Some(s.prompt_tokens)),
                ("completion-tokens", Some(s.completion_tokens)),
                ("prefix-tokens", s.prefix_tokens),
                ("images", s.images),
                ("started-at-ms", Some(s.started_at_ms)),
                ("ended-at-ms", Some(s.ended_at_ms)),
            ];
            for (key, v) in counts {
                if v.is_some_and(|v| v > MOST) {
                    return Err(refuse(format!("In the trace in '{file}', {at} says {key} {}, above the most a trace may say (2^53).", v.unwrap_or(0))));
                }
            }
            if let Some(prefix) = s.prefix_tokens
                && prefix > s.prompt_tokens
            {
                return Err(refuse(format!(
                    "In the trace in '{file}', {at} says {prefix} prefix-tokens of a prompt of {}: a prefix is part of the prompt.",
                    s.prompt_tokens
                )));
            }
            if s.ended_at_ms < s.started_at_ms {
                return Err(refuse(format!(
                    "In the trace in '{file}', {at} ends at {} ms, before it starts at {} ms.",
                    s.ended_at_ms, s.started_at_ms
                )));
            }
            if let Some(a) = s.audio_seconds
                && !(a.is_finite() && a >= 0.0)
            {
                return Err(refuse(format!("In the trace in '{file}', {at} says audio-seconds {a}, which is no length of audio.")));
            }
            prompt = prompt.checked_add(s.prompt_tokens).filter(|t| *t <= MOST).ok_or_else(|| {
                refuse(format!("The trace in '{file}' asks for more prompt tokens in all than the most a trace may say (2^53)."))
            })?;
            completion = completion.checked_add(s.completion_tokens).filter(|t| *t <= MOST).ok_or_else(|| {
                refuse(format!("The trace in '{file}' asks for more completion tokens in all than the most a trace may say (2^53)."))
            })?;
        }
        run.steps.sort_by_key(|s| s.step);
        if let Some(w) = run.steps.windows(2).find(|w| w[0].step == w[1].step) {
            return Err(refuse(format!("In the trace in '{file}', case '{}' has step {} twice.", run.case, w[0].step)));
        }
        for w in run.steps.windows(2) {
            if w[1].started_at_ms < w[0].ended_at_ms {
                return Err(refuse(format!(
                    "In the trace in '{file}', step {} of case '{}' starts before step {} ends.",
                    w[1].step, run.case, w[0].step
                )));
            }
        }
    }
    t.runs.sort_by(|a, b| (&a.case, &a.agent).cmp(&(&b.case, &b.agent)));
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = r#"{"trace-version": 1, "workspace": "w",
 "runs": [{"case": "02", "agent": "a", "steps": [
   {"step": 2, "prompt-tokens": 4890, "completion-tokens": 260, "prefix-tokens": 3380, "started-at-ms": 41000, "ended-at-ms": 42900},
   {"step": 1, "prompt-tokens": 4120, "completion-tokens": 310, "prefix-tokens": 3380, "images": 1, "started-at-ms": 0, "ended-at-ms": 2100}]},
  {"case": "01", "agent": "a", "steps": []}]}"#;

    /// Mutation, measured: dropping `deny_unknown_fields` from `TraceStep`
    /// fails the unknown key; not sorting steps fails the order; accepting a
    /// step that starts before the last ends fails the overlap.
    #[test]
    fn a_trace_reads_strictly_and_in_order() {
        let t = read_trace(TRACE, "t.json").unwrap_or_else(|d| panic!("{d:?}"));
        assert_eq!(t.runs[0].case, "01");
        assert_eq!(t.runs[1].steps.iter().map(|s| s.step).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(t.runs[1].steps[0].images, Some(1));
        let unknown = read_trace(&TRACE.replace("\"images\": 1", "\"machine\": \"x\""), "t.json").unwrap_err();
        assert_eq!(unknown[0].rule, TRACE_DOES_NOT_READ);
        assert!(unknown[0].message.contains("machine"));
        assert!(read_trace(&TRACE.replace("\"started-at-ms\": 41000", "\"started-at-ms\": 1000"), "t.json").is_err());
        assert!(read_trace(&TRACE.replace("\"trace-version\": 1", "\"trace-version\": 2"), "t.json").is_err());
    }

    /// Mutation, measured: dropping any one of the checks of `read_trace`
    /// fails the assertion that names it.
    #[test]
    fn a_trace_that_cannot_be_a_run_is_refused() {
        let refused = |from: &str, to: &str, says: &str| {
            let text = TRACE.replacen(from, to, 1);
            assert_ne!(text, TRACE, "{from}");
            let d = read_trace(&text, "t.json").expect_err(says);
            assert_eq!(d[0].rule, TRACE_DOES_NOT_READ);
            assert!(d[0].message.contains(says), "{says}: {}", d[0].message);
        };
        refused("\"prefix-tokens\": 3380, \"started-at-ms\": 41000", "\"prefix-tokens\": 9000, \"started-at-ms\": 41000", "a prefix is part of the prompt");
        refused("\"started-at-ms\": 0, \"ended-at-ms\": 2100", "\"started-at-ms\": 3000, \"ended-at-ms\": 2100", "before it starts");
        refused("{\"step\": 2,", "{\"step\": 1,", "has step 1 twice");
        refused("\"case\": \"01\"", "\"case\": \"02\"", "run twice");
        refused("\"prompt-tokens\": 4890", "\"prompt-tokens\": 18446744073709551615", "above the most");
        refused("\"images\": 1", "\"audio-seconds\": -1.0", "no length of audio");
        let big = format!("\"prompt-tokens\": {}, \"completion-tokens\": 260, \"prefix-tokens\": 0", MOST);
        refused("\"prompt-tokens\": 4890, \"completion-tokens\": 260, \"prefix-tokens\": 3380", &big, "in all");
    }
}
