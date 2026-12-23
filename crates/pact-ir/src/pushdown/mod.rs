//! **Pushdown: ceilings and where they trip** (docs/101 §7.4; docs/102 §5.4
//! (9), §7.4 V14–V15; plan §4.6).
//!
//! Owner: slice S6. The foundation wrote the types and signatures below; S6
//! fills the bodies in the submodules and may ADD public items here, but
//! never changes or removes one the foundation wrote.
//!
//! An agent's ceilings (`limits:`) must trip at the same attempt whether the
//! agent runs its loop itself ([`trips_unlowered`]) or a deployment serves it
//! as a fork ([`trips_lowered`]), the per-attempt usage reaching the run
//! record through the lowering's meters (`spec/serving-ir.yaml`
//! `ceilings:`). Nothing here computes a value from a `let:` name.

use pact_control::walker::WalkPlan;
use pact_doc::Node;
use serde_json::{Value, json};

use crate::Refusal;
use crate::ir::Lowering;

mod ceilings;
mod trips;

/// One ceiling an agent writes under `limits:` (`tokens-at-most: 4000`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ceiling {
    pub word: String,
    pub value: String,
}

/// What one attempt used.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AttemptUsage {
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cost: Option<f64>,
    pub tool_calls: u64,
    pub seconds: Option<f64>,
}

/// Where a ceiling trips: the attempt (0-based) it trips at, or `None` when
/// it never trips.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Trip {
    pub ceiling: String,
    pub at_attempt: Option<usize>,
}

impl Trip {
    pub fn to_json(&self) -> Value {
        json!({"ceiling": self.ceiling, "at-attempt": self.at_attempt})
    }
}

/// The ceilings `agent` of `workspace` (the loaded workspace) writes, sorted
/// by word.
pub fn ceilings(workspace: &Node, agent: &str) -> Vec<Ceiling> {
    ceilings::ceilings(workspace, agent)
}

/// Where each ceiling trips when the agent runs its loop itself: each
/// attempt a step, then the settle step when there is one.
pub fn trips_unlowered(ceilings: &[Ceiling], usage: &[AttemptUsage], settle: Option<&AttemptUsage>) -> Vec<Trip> {
    trips::unlowered(ceilings, usage, settle)
}

/// Where each ceiling trips on the served form: per-attempt usage through the
/// walker's billing and the lowering's meters.
pub fn trips_lowered(ceilings: &[Ceiling], lowering: &Lowering, walk: &WalkPlan, usage: &[AttemptUsage]) -> Vec<Trip> {
    trips::lowered(ceilings, lowering, walk, usage)
}

// ---- S6 additions (phases 5-6) ----

/// The attribute of a lowering's `from` node that holds the agent's
/// ceilings, word → value ([`ceilings_attr`]); read by V15
/// (`invariants::conservation`). The builder of a served loop's lowering
/// (S2) writes it from [`ceilings`].
pub const CEILINGS_ATTR: &str = "ceilings";

/// The attribute of a lowering's realising node or hyperedge that lists the
/// meters the walker reports for every attempt ([`per_attempt`]); read by
/// V15. The builder of a served loop's lowering writes it from the
/// deployment's walk plan.
pub const PER_ATTEMPT_ATTR: &str = "per-attempt";

/// The meters `walk` reports for every attempt: the union of its forks'
/// `per_attempt`, sorted, once each. Empty when the route forks nowhere.
pub fn per_attempt(walk: &WalkPlan) -> Vec<String> {
    let mut out: Vec<String> = walk.hops.iter().filter_map(|h| h.fork.as_ref()).flat_map(|f| f.per_attempt.iter().cloned()).collect();
    out.sort();
    out.dedup();
    out
}

/// `ceilings` as the [`CEILINGS_ATTR`] attribute's value: `{word: value}`.
pub fn ceilings_attr(ceilings: &[Ceiling]) -> Value {
    Value::Object(ceilings.iter().map(|c| (c.word.clone(), Value::String(c.value.clone()))).collect())
}

/// The refusals of serving `agent`'s loop stage at `loop_path`
/// (`loops.<loop>.steps.<stage>`, `served-as.loop`) of `workspace` as one
/// forked request, that only the workspace can show ([`served_stage`], read
/// off the stage as written). The IR builder holds every served stage to
/// the same rules through its L0 node.
///
/// A path that names no stage of the workspace (a shipped loop, referenced
/// by S2's form) is not refused here.
pub fn served_loop(workspace: &Node, agent: &str, loop_path: &str) -> Vec<Refusal> {
    let Some(stage) = pact_loader::serving::at(workspace, loop_path) else {
        return Vec::new();
    };
    let forks = stage.get("forks").and_then(pact_loader::serving::text_of).is_some_and(|t| matches!(t.as_str(), "yes" | "true" | "on"));
    let then: Vec<String> = stage.get("then").and_then(Node::as_map).map(|m| m.keys().cloned().collect()).unwrap_or_default();
    served_stage(agent, loop_path, forks, &then)
}

/// The refusals of serving a stage at `loop_path` of `agent`'s loop as one
/// forked request, from what the stage says — whether it forks (`forks:
/// yes`) and the outcomes of its `then:` — as the workspace or the IR's L0
/// node holds them:
///
/// - `serving/a-served-loop-whose-stage-does-not-fork` when it does not
///   fork: its attempts each read the one before, so serving them as
///   independent parallel attempts would answer another question;
/// - `serving/a-served-loop-that-calls-tools` when it may call a tool (its
///   `then:` has a `used-a-tool` branch): a tool call is the agent's
///   runtime's, never a deployment's, so a served stage cannot make one.
pub fn served_stage(agent: &str, loop_path: &str, forks: bool, then: &[String]) -> Vec<Refusal> {
    let mut out = Vec::new();
    if !forks {
        out.push(
            Refusal::new(
                pact_loader::serving::pushdown::STAGE_DOES_NOT_FORK,
                format!(
                    "The stage at {loop_path}, which '{agent}' is bound to have served as one forked request, does not fork (`forks: yes`): each attempt reads the one before"
                ),
                "a served stage whose attempts are independent (`forks: yes`)",
                "a stage that runs its attempts one after another",
                format!("Take `served-as:` off '{agent}' so it runs the loop itself, or serve a stage that forks."),
            )
            .on(loop_path.to_string()),
        );
    }
    if then.iter().any(|t| t == USED_A_TOOL) {
        out.push(
            Refusal::new(
                pact_loader::serving::pushdown::CALLS_TOOLS,
                format!(
                    "The stage at {loop_path}, which '{agent}' is bound to have served as one forked request, may call a tool (its `then:` has `{USED_A_TOOL}`), and a deployment serving it cannot make a tool call"
                ),
                "a served stage whose `then:` has no tool branch",
                "",
                format!("Take `served-as:` off '{agent}' so it runs the loop itself, or serve a loop whose stage calls no tool."),
            )
            .on(loop_path.to_string()),
        );
    }
    out
}

/// The branch of a loop stage's `then:` taken after a tool call.
pub const USED_A_TOOL: &str = "used-a-tool";

/// Lay on each fork hyperedge of `ir` (`<step id>/together`, as the builder
/// names a `together:` step's) the meters the walker's plan of `rd` reports
/// for every attempt of that fork ([`PER_ATTEMPT_ATTR`]), so V15 can hold a
/// served loop's lowering to them. A fork the plan has no hop for is left
/// as it is. Pure: reads `rd`, writes only those attributes.
///
/// The builder calls it after its steps and before the invariants (request
/// S6-R4: one line in `build/mod.rs`).
pub fn annotate(ir: &mut crate::ir::Ir, rd: &pact_loader::serving::resolved::ResolvedDeployment) {
    let walk = pact_control::walker::plan::plan(rd);
    for f in walk.hops.iter().filter_map(|h| h.fork.as_ref()) {
        let id = format!("{}/together", f.step);
        if let Some(h) = ir.hyperedges.iter_mut().find(|h| h.id == id) {
            h.attrs.insert(PER_ATTEMPT_ATTR.to_string(), json!(f.per_attempt));
        }
    }
}
