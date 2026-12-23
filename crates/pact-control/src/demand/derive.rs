//! **Deriving demand** (docs/101 §5.1): what a workspace asks of its
//! models, read from the workspace (loaded clean) and, where there is one, an
//! eval trace. Never authored, and never guessed.
//!
//! | From | To |
//! |---|---|
//! | `limits.first-reply-within`, `per-word-under`, `finishes-within` | `promises`, as written |
//! | `limits.measured-at` | `promises.statistic`, as written: the quantile a binding holds the promises at (D12) |
//! | `limits.feel`, through `spec/serving-fit.yaml` `feels:` | the promise words the agent did not write, marked **implied** (a verdict resting on one is provisional) |
//! | the trace's `prompt-tokens`, `completion-tokens`, `images`, `audio-seconds` | one request shape, share 1: `text-tokens` in and out, `images` and `audio-seconds` in |
//! | steps per run, under `limits.steps-at-most` | `turns.per-session` |
//! | `started-at-ms(k+1) − ended-at-ms(k)` | `turns.gap`, written as the p95, the whole spread kept |
//! | `prefix-tokens` | `reuse.shared-prefix-tokens`; unknown unless every step says it |
//! | Σ prompt tokens, with and without the repeated prefix | `totals` (docs/26 §6, both bounds) |
//! | `needs.tool-calling`, `context-at-least`, the modalities | `requirements`, reported and never refused |
//! | workflows' `data-stays-in`; `allow-egress` | `residency`; `requirements.allow-egress` |
//! | — | `volume`: always the host's |
//!
//! One demand per model each agent binds, named by the agent: its `model:`
//! (the first of a fallback list; `unpinned` when PACT picks by `needs:`), and
//! its `model-for-checking:` when it writes one. A team member is an agent of
//! its own, so a member on another model is a demand of its own. Two agents
//! pinning one model give two demands: their sessions are separate runs, and
//! the host adds them.
//!
//! Every list is sorted: demands by (agent, model), words by name.

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::{text_of, words};

use super::trace::TraceStep;
use super::{Demand, RequestShape, Spread, Totals, Trace, Turns, spread};
use crate::Refusal;

/// What a demand says of volume: it is the host's, never the trace's.
pub const VOLUME: &str = "the host's";

/// What a demand says of the model when the agent pins none.
pub const UNPINNED: &str = "unpinned";

/// What every measured line says when there is no trace.
pub const NO_TRACE: &str = "no trace";

/// The promise words an agent's `limits:` and a deployment's `promises:`
/// share (docs/101 §4.9: one duration means one thing at both ends).
pub const PROMISE_WORDS: [&str; 3] = ["first-reply-within", "per-word-under", "finishes-within"];

/// The word under `Demand.promises` that says which statistic the promises
/// are held at (an agent's `limits.measured-at`; a deployment's
/// `promises.statistic`).
pub const STATISTIC: &str = "statistic";

/// The `needs:` words that ask something of serving rather than of the
/// model's quality (docs/101 §5.1).
const SERVING_NEEDS: [&str; 6] = ["tool-calling", "context-at-least", "images", "audio", "video", "documents"];

/// One derived demand, with what could not be measured and why.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Derived {
    pub demand: Demand,
    /// Measured line → why it is unknown (`requests` → `no trace`).
    pub unknown: BTreeMap<String, String>,
    /// The mean gap in seconds, printed beside the spread; never compared.
    pub gap_mean_seconds: Option<f64>,
    /// How many runs of the trace this demand was read from.
    pub runs: usize,
    /// `limits.steps-at-most`, the bound `turns.per-session` is measured under.
    pub steps_at_most: Option<u64>,
}

/// [`derive_all`], demands only.
pub fn derive(workspace: &Node, trace: Option<&Trace>, agent: Option<&str>) -> Result<Vec<Demand>, Vec<Refusal>> {
    derive_all(workspace, trace, agent).map(|all| all.into_iter().map(|d| d.demand).collect())
}

/// Every demand of `workspace` (one agent's, when `agent` is given), read
/// from `trace` when there is one.
///
/// Refused when the agent is not the workspace's, when the trace is another
/// workspace's, or when it holds runs of an agent the workspace does not have.
pub fn derive_all(workspace: &Node, trace: Option<&Trace>, agent: Option<&str>) -> Result<Vec<Derived>, Vec<Refusal>> {
    let name = workspace.get("name").and_then(text_of).unwrap_or_default();
    let agents: BTreeMap<String, &Node> = workspace
        .get("agents")
        .and_then(Node::as_map)
        .map(|m| m.iter().filter(|(_, e)| !is_base(&e.node)).map(|(k, e)| (k.clone(), &e.node)).collect())
        .unwrap_or_default();
    let mut refusals = Vec::new();
    if agents.is_empty() {
        refusals.push(Refusal::new(
            "demand/a-workspace-with-no-agent",
            format!("the workspace '{name}' has no agent"),
            "an agent whose calls make a demand",
            "none",
            "Give the workspace an agent under `agents/`.",
        ));
    }
    if let Some(a) = agent
        && !agents.contains_key(a)
    {
        refusals.push(Refusal::new(
            "demand/no-such-agent",
            format!("the workspace '{name}' has no agent '{a}'"),
            a.to_string(),
            agents.keys().cloned().collect::<Vec<_>>().join(", "),
            "Name one of the workspace's agents with `--agent`.",
        ));
    }
    if let Some(t) = trace {
        if t.workspace != name {
            refusals.push(Refusal::new(
                "demand/a-trace-of-another-workspace",
                format!("the trace is of the workspace '{}', not '{name}'", t.workspace),
                name.clone(),
                t.workspace.clone(),
                "Give the trace of this workspace's own eval run.",
            ));
        }
        let mut strangers: Vec<&str> =
            t.runs.iter().map(|r| r.agent.as_str()).filter(|a| !agents.contains_key(*a)).collect();
        strangers.sort();
        strangers.dedup();
        for s in strangers {
            refusals.push(Refusal::new(
                "demand/a-trace-of-another-workspace",
                format!("the trace has runs of an agent '{s}' the workspace '{name}' does not have"),
                agents.keys().cloned().collect::<Vec<_>>().join(", "),
                s.to_string(),
                "Give the trace of this workspace's own eval run, taken from the tree as it is now.",
            ));
        }
    }
    if !refusals.is_empty() {
        return Err(refusals);
    }
    let fit = pact_loader::serving::lock::serving_fit();
    let residency = residency(workspace);
    let egress = egress(workspace);
    let mut out = Vec::new();
    for (key, node) in &agents {
        if agent.is_some_and(|a| a != key) {
            continue;
        }
        let promised = promises(node, fit.as_ref());
        let mut requirements = requirements(node);
        if let Some(e) = &egress {
            requirements.insert("allow-egress".into(), e.clone());
        }
        let steps_at_most = at_u64(node, "limits", "steps-at-most");
        if let Some(n) = steps_at_most {
            requirements.insert("steps-at-most".into(), n.to_string());
        }
        let model = words(node.get("model")).into_iter().next().unwrap_or_else(|| UNPINNED.to_string());
        let base = Demand {
            workspace: name.clone(),
            agent: Some(key.clone()),
            model,
            promises: promised.0.clone(),
            implied: promised.1.clone(),
            requirements,
            residency: residency.clone(),
            volume: VOLUME.to_string(),
            ..Demand::default()
        };
        let mut derived = Derived { demand: base.clone(), steps_at_most, ..Derived::default() };
        if let Some(why) = &promised.2 {
            derived.unknown.insert("promises".into(), why.clone());
        }
        measure(&mut derived, trace, key);
        out.push(derived);
        if let Some(checking) = node.get("model-for-checking").and_then(text_of) {
            let mut d = Derived { demand: Demand { model: checking, ..base }, steps_at_most, ..Derived::default() };
            let why = if trace.is_some() {
                "the trace does not say which steps the checking model took"
            } else {
                NO_TRACE
            };
            for line in MEASURED {
                d.unknown.insert(line.to_string(), why.to_string());
            }
            out.push(d);
        }
    }
    out.sort_by(|a, b| (&a.demand.agent, &a.demand.model).cmp(&(&b.demand.agent, &b.demand.model)));
    Ok(out)
}

/// The lines a trace measures.
const MEASURED: [&str; 4] = ["requests", "turns", "reuse", "totals"];

/// The promises of `agent`, the words implied by its `feel:`, and why the
/// feel implied nothing when it names no row.
fn promises(agent: &Node, fit: Option<&Node>) -> (BTreeMap<String, String>, Vec<String>, Option<String>) {
    let limits = agent.get("limits");
    let mut written = BTreeMap::new();
    for word in PROMISE_WORDS {
        if let Some(v) = limits.and_then(|l| l.get(word)).and_then(text_of) {
            written.insert(word.to_string(), v);
        }
    }
    // The statistic the agent's limits are measured at, in the deployment's
    // word for it (`promises.statistic`): a binding reads a promise at that
    // quantile, never at a lower one (D12). Written, never implied.
    if let Some(at) = limits.and_then(|l| l.get("measured-at")).and_then(text_of) {
        written.insert(STATISTIC.to_string(), at);
    }
    let mut implied = Vec::new();
    let mut why = None;
    if let Some(feel) = limits.and_then(|l| l.get("feel")).and_then(text_of) {
        let row = fit
            .and_then(|f| f.get("feels"))
            .and_then(Node::as_list)
            .unwrap_or_default()
            .iter()
            .find(|r| r.get("feel").and_then(text_of).as_deref() == Some(feel.as_str()));
        match row.and_then(Node::as_map) {
            Some(row) => {
                for (word, e) in row {
                    if word == "feel" || written.contains_key(word) || !PROMISE_WORDS.contains(&word.as_str()) {
                        continue;
                    }
                    if let Some(v) = text_of(&e.node) {
                        written.insert(word.clone(), v);
                        implied.push(word.clone());
                    }
                }
            }
            None => why = Some(format!("`feel: {feel}` has no row under `feels:` in spec/serving-fit.yaml")),
        }
    }
    implied.sort();
    (written, implied, why)
}

/// The `needs:` words that ask something of serving.
fn requirements(agent: &Node) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for word in SERVING_NEEDS {
        if let Some(v) = agent.get("needs").and_then(|n| n.get(word)).and_then(text_of) {
            out.insert(word.to_string(), v);
        }
    }
    out
}

/// Where the workspace's data stays: the regions its workflows name.
fn residency(workspace: &Node) -> Option<String> {
    let mut regions: Vec<String> = workspace
        .get("workflows")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter_map(|(_, e)| e.node.get("data-stays-in").and_then(text_of))
        .collect();
    regions.sort();
    regions.dedup();
    (!regions.is_empty()).then(|| regions.join(", "))
}

/// The workspace's `allow-egress:` as written: `none` for an empty list.
fn egress(workspace: &Node) -> Option<String> {
    let line = workspace.get("allow-egress")?;
    let mut w = words(Some(line));
    w.sort();
    Some(if w.is_empty() { "none".to_string() } else { w.join(", ") })
}

/// A base agent (`base: yes`) is only ever built on, never run, so it asks
/// nothing of a model.
fn is_base(agent: &Node) -> bool {
    agent.get("base").and_then(text_of).as_deref().is_some_and(|b| matches!(b, "yes" | "true" | "on"))
}

fn at_u64(node: &Node, group: &str, field: &str) -> Option<u64> {
    node.get(group).and_then(|g| g.get(field)).and_then(text_of).and_then(|t| t.parse().ok())
}

/// Fill the measured lines of `derived` from the runs of `agent` in `trace`.
fn measure(derived: &mut Derived, trace: Option<&Trace>, agent: &str) {
    let Some(trace) = trace else {
        for line in MEASURED {
            derived.unknown.insert(line.to_string(), NO_TRACE.to_string());
        }
        return;
    };
    let runs: Vec<&[TraceStep]> =
        trace.runs.iter().filter(|r| r.agent == agent).map(|r| r.steps.as_slice()).filter(|s| !s.is_empty()).collect();
    derived.runs = runs.len();
    if runs.is_empty() {
        for line in MEASURED {
            derived.unknown.insert(line.to_string(), format!("the trace has no run of '{agent}'"));
        }
        return;
    }
    let steps: Vec<&TraceStep> = runs.iter().flat_map(|r| r.iter()).collect();
    let d = &mut derived.demand;

    // One request shape, share 1: every step is a request.
    let tokens_in = spread::of_counts(&steps.iter().map(|s| s.prompt_tokens).collect::<Vec<_>>());
    let tokens_out = spread::of_counts(&steps.iter().map(|s| s.completion_tokens).collect::<Vec<_>>());
    let images = steps
        .iter()
        .any(|s| s.images.is_some())
        .then(|| spread::of_counts(&steps.iter().map(|s| s.images.unwrap_or(0)).collect::<Vec<_>>()))
        .flatten();
    let audio = steps
        .iter()
        .any(|s| s.audio_seconds.is_some())
        .then(|| spread::of(&steps.iter().map(|s| s.audio_seconds.unwrap_or(0.0)).collect::<Vec<_>>()))
        .flatten();
    if let (Some(input), Some(output)) = (tokens_in, tokens_out) {
        d.requests = vec![RequestShape { share: 1.0, input, output, images, audio_seconds: audio }];
    }

    // Turns: steps per run, and the gaps between them.
    let per_session = spread::of_counts(&runs.iter().map(|r| r.len() as u64).collect::<Vec<_>>());
    let gaps: Vec<f64> = runs
        .iter()
        .flat_map(|r| r.windows(2).map(|w| (w[1].started_at_ms.saturating_sub(w[0].ended_at_ms)) as f64 / 1000.0))
        .collect();
    derived.gap_mean_seconds = spread::mean(&gaps);
    match (per_session, spread::of(&gaps)) {
        (Some(per_session), Some(gap_seconds)) => d.turns = Some(Turns { per_session, gap_seconds }),
        (Some(per_session), None) => {
            d.turns = Some(Turns { per_session, gap_seconds: Spread::default() });
            derived.unknown.insert("turns.gap".into(), "no run of the trace has two steps".into());
        }
        _ => {}
    }

    // Reuse: only when every step says how much of it repeats.
    let prefixes: Vec<u64> = steps.iter().filter_map(|s| s.prefix_tokens).collect();
    if prefixes.len() == steps.len() {
        d.reuse = spread::of_counts(&prefixes);
    } else {
        let without = steps.len() - prefixes.len();
        derived.unknown.insert(
            "reuse".into(),
            format!("{without} of {} steps do not say `prefix-tokens`, and reuse is never estimated", steps.len()),
        );
    }

    // docs/26 §6: what the model reads, without reuse and with it.
    let without: u64 = steps.iter().map(|s| s.prompt_tokens).sum();
    let with: u64 = steps.iter().map(|s| s.prompt_tokens.saturating_sub(s.prefix_tokens.unwrap_or(0))).sum();
    d.totals = Totals { input_without_reuse: without, input_with_reuse: with };
}
