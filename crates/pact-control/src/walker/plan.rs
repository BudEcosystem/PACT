//! **The walker's plan** (docs/102 §6.6, §6.8): a pure function of the
//! resolved deployment (and, for how each scorer is answered, the scorer
//! records it names).
//!
//! | Part | Read from |
//! |---|---|
//! | hops | every route step the walker walks (`StepNode.walked`), one per pair of pools that run its two works; id the step's, or `<step>/<from-pool>-><to-pool>` when a work runs on several pools; sorted by id |
//! | dispatch | `Local` when both works run on one pool, or the edge hands nothing over that is engine state; `StageContract` when the edge's `protocol` says both engines take it; `Protocol` from the edge's protocol entry otherwise ([`super::dispatch`]) |
//! | pairs-within | `route.pairs-within` in the fields table; `revision` when it is not written |
//! | choosers | per scorer, its `weight`, `at` and `keeps`, and how it is answered: `gateway` when its record says how a gateway knows it (`rendered-as`), `remote` when a pool answers it (`remote`), else `walker` |
//! | billing | how many of the steps one request takes bill the prompt (`bills: prompt` or `all`) and how many the completion (`completion` or `all`): the most over the works a request may start at |
//! | ways in and out | `starts-at`, `also-starts-at`, `answers-from`, `turns-at-most`, each `rounds:` bound, `splits`, `when-the-picker-is-down`, each line of `hand-offs:` |
//! | fork, join | a step written `together:` or `waits-for:` ([`super::fork`], phase 5): width, warm-up, `let`s, the stop rule, per-attempt meters; `until` |
//! | mirrors | [`super::mirror::mirrors`] (phase 6) |
//!
//! **Refusals.**
//!
//! | Rule | When |
//! |---|---|
//! | `serving/kv-across-fingerprints` | a hop hands engine state between two pools under `pairs-within: fingerprint`, and the two ports' state fingerprints are known and differ (no member of one can be paired with a member of the other), or are not known (nothing shows a pair is in one state) |
//! | `serving/prompt-billed-twice` | more than one step a request can take from one of its starts bills the prompt; `pact check` refuses it first |
//! | `serving/a-scorer-no-pool-answers` | a scorer whose record says a pool answers it (`remote`) names no `by-pool`, or a pool that runs no work of the record's `work-kind` (the operator pool) |
//! | `serving/a-recompute-the-receiver-cannot-run` | a hop's protocol says `on-producer-failure: recompute`, and the consumer's pool cannot run the producer's work (docs/102 §10: recompute only where the receiver can run it) |
//! | `serving/engine-state-with-no-protocol` | a hop hands engine state between two pools and the resolved deployment says nothing carries it (the checker refuses this first; the walker does not plan it as forwarding) |
//!
//! **Scorers.** The resolved deployment names each scorer's record but does
//! not carry what the record says (request S2-R1 in the slice's notes:
//! the chooser node should). Until it does, [`plan()`] plans every scorer as
//! carried by the walker unless it is given the records' facts
//! ([`plan_with`], [`scorers`]); `pact walk` gives them.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::{Direction, EdgeNode, PortNode, ResolvedDeployment, StepNode};

use super::{ChooserPlan, DispatchPlan, Hop, WalkPlan};
use crate::Refusal;

/// A hop's members are paired within one revision when nothing says.
pub const PAIRS_WITHIN_ABSENT: &str = "revision";

/// The fields-table path of `route.pairs-within`.
pub const PAIRS_WITHIN: &str = "route.pairs-within";

pub const KV_ACROSS_FINGERPRINTS: &str = "serving/kv-across-fingerprints";
pub use pact_loader::serving::route::PROMPT_BILLED_TWICE;
pub const NO_POOL_ANSWERS: &str = "serving/a-scorer-no-pool-answers";
pub const STATE_WITH_NO_PROTOCOL: &str = "serving/engine-state-with-no-protocol";
pub const RECOMPUTE_CANNOT_RUN: &str = "serving/a-recompute-the-receiver-cannot-run";

/// How a gateway answers a scorer it does not have: a pool of the
/// deployment, within a latency budget (`remote:` of a scorer record).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub work_kind: String,
    pub within: String,
}

/// What a scorer's record says of how it is answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScorerFacts {
    /// render-target record → the name its gateway knows the scorer by.
    pub rendered_as: BTreeMap<String, String>,
    pub remote: Option<Remote>,
}

/// Scorer name → what its record says.
pub type Scorers = BTreeMap<String, ScorerFacts>;

/// What the records of `rd`'s scorers say (`records/scorers/<scorer>`).
pub fn scorers(cat: &Catalogue, rd: &ResolvedDeployment) -> Scorers {
    let mut out = Scorers::new();
    for c in &rd.route.choosers {
        let Some(record) = cat.records("scorers", &c.scorer) else {
            continue;
        };
        let rendered_as = record
            .get("rendered-as")
            .and_then(pact_doc::Node::as_map)
            .into_iter()
            .flatten()
            .filter_map(|(target, e)| pact_loader::serving::text_of(&e.node).map(|n| (target.clone(), n)))
            .collect();
        let remote = record.get("remote").and_then(|r| {
            Some(Remote {
                work_kind: pact_loader::serving::text_of(r.get("work-kind")?)?,
                within: pact_loader::serving::text_of(r.get("within")?)?,
            })
        });
        out.insert(c.scorer.clone(), ScorerFacts { rendered_as, remote });
    }
    out
}

/// The walker's plan of `rd` alone: every scorer planned as the walker's,
/// since the resolved deployment does not carry its record's facts yet
/// (request S2-R1). `walker::plan` is to delegate here (request S2-R2).
pub fn plan(rd: &ResolvedDeployment) -> WalkPlan {
    plan_with(rd, &Scorers::new())
}

/// The walker's plan of `rd`, with what each scorer's record says.
pub fn plan_with(rd: &ResolvedDeployment, scorers: &Scorers) -> WalkPlan {
    let revision = rd.revision.lock.clone().unwrap_or_else(|| rd.revision.spec.clone());
    let pairs_within = rd
        .field(PAIRS_WITHIN)
        .and_then(|f| f.value.as_str())
        .unwrap_or(PAIRS_WITHIN_ABSENT)
        .to_string();
    let mut refusals = Vec::new();
    let (forks, joins, unread) = super::fork::forks(rd, &revision);
    refusals.extend(unread);
    let mut hops = Vec::new();
    for step in rd.route.steps.iter().filter(|s| s.walked) {
        let mut these = hops_of(rd, step, &revision, &pairs_within, &mut refusals);
        for h in &mut these {
            h.fork = forks.get(&step.id).cloned();
            h.join = joins.get(&step.id).cloned();
        }
        hops.extend(these);
    }
    hops.sort_by(|a, b| a.id.cmp(&b.id));

    let billing = billing(rd);
    if let Some((n, billed)) = most_billed(rd, "prompt").filter(|(n, _)| *n > 1) {
        refusals.push(
            Refusal::new(
                PROMPT_BILLED_TWICE,
                format!(
                    "{n} steps one request takes through the route of '{}' bill the prompt ({}), so a caller would pay for one prompt {n} times",
                    rd.deployment,
                    billed.iter().map(|s| format!("{} -> {}", s.from, s.to)).collect::<Vec<_>>().join(", ")
                ),
                "the prompt billed once per request",
                "",
                "Write `bills: prompt` (or `all`) on the one step that reads the prompt, and `bills: completion` or `none` on the others.",
            )
            .on("route.then"),
        );
    }

    let mut choosers: Vec<ChooserPlan> = rd
        .route
        .choosers
        .iter()
        .map(|c| {
            let by_pool = rd
                .field(&format!("route.chooses-by.{}.by-pool", c.scorer))
                .and_then(|f| f.value.as_str())
                .map(str::to_string);
            let facts = scorers.get(&c.scorer).cloned().unwrap_or_default();
            let (how, within) = if !facts.rendered_as.is_empty() {
                ("gateway", None)
            } else if let Some(remote) = &facts.remote {
                if let Some(r) = operator_pool(rd, &c.scorer, by_pool.as_deref(), remote) {
                    refusals.push(r);
                }
                ("remote", Some(remote.within.clone()))
            } else {
                ("walker", None)
            };
            ChooserPlan {
                scorer: c.scorer.clone(),
                at: c.at.clone(),
                how: how.to_string(),
                by_pool,
                within,
                weight: c.weight,
                keeps: c.keeps.clone(),
            }
        })
        .collect();
    choosers.sort_by(|a, b| a.scorer.cmp(&b.scorer));

    WalkPlan {
        deployment: rd.deployment.clone(),
        revision,
        api: rd.route.api.clone(),
        starts_at: rd.route.starts_at.clone(),
        hops,
        choosers,
        // The value the fields table holds, written or not, as a render
        // target reads it.
        picker_fallback: rd
            .field("route.when-the-picker-is-down")
            .and_then(|f| f.value.as_str().map(str::to_string))
            .or_else(|| rd.route.picker_fallback.clone()),
        billing,
        refusals,
        mirrors: super::mirror::mirrors(rd),
        also_starts_at: rd.route.also_starts_at.clone(),
        answers_from: rd.route.answers_from.clone(),
        turns_at_most: rd.route.turns_at_most,
        rounds: rd.route.rounds.iter().map(|r| (r.work.clone(), r.at_most.clone())).collect(),
        hand_offs: hand_offs(rd),
        splits: rd
            .fields
            .iter()
            .filter_map(|f| Some((f.path.strip_prefix("route.splits.")?.to_string(), f.value.clone())))
            .collect(),
    }
}

/// Every line of `hand-offs:` as the fields table holds it, by hand-off: a
/// hop says how two pools exchange a request; a kept state brought back
/// (`every: turn`) is no hop, and how old what is handed on may be is said
/// here alone. All but `protocol:`, which is the hop's own `dispatch`: the
/// plan is the same whichever connector carries it.
fn hand_offs(rd: &ResolvedDeployment) -> BTreeMap<String, serde_json::Value> {
    let mut out: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    for f in &rd.fields {
        let Some((name, key)) = f.path.strip_prefix("hand-offs.").and_then(|r| r.split_once('.')) else {
            continue;
        };
        if key == "protocol" {
            continue;
        }
        let of = out.entry(name.to_string()).or_insert_with(|| serde_json::json!({}));
        if let Some(m) = of.as_object_mut() {
            m.insert(key.to_string(), f.value.clone());
        }
    }
    out
}

/// The most steps one request takes that bill `quantity`, and those steps,
/// over the works a request may start at
/// ([`pact_loader::serving::route::billed_from`]); `None` when none does.
fn most_billed<'a>(rd: &'a ResolvedDeployment, quantity: &str) -> Option<(u32, Vec<&'a StepNode>)> {
    let r = &rd.route;
    let steps: Vec<(&str, &str, Option<&str>)> = r.steps.iter().map(|s| (s.from.as_str(), s.to.as_str(), s.bills.as_deref())).collect();
    let mut starts: Vec<String> = r.starts_at.iter().chain(&r.also_starts_at).cloned().collect();
    if starts.is_empty() {
        // A route that names no start is counted whole.
        starts = r.steps.iter().map(|s| s.from.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    }
    let (_, most) = pact_loader::serving::route::billed_from(&steps, &starts, quantity)
        .into_iter()
        .max_by(|a, b| a.1.len().cmp(&b.1.len()).then_with(|| b.0.cmp(&a.0)))?;
    let mut billed: Vec<&StepNode> = most.iter().map(|i| &r.steps[*i]).collect();
    billed.sort_by(|a, b| a.id.cmp(&b.id));
    (!billed.is_empty()).then_some((billed.len() as u32, billed))
}

/// Quantity → how many of the steps one request takes bill it.
fn billing(rd: &ResolvedDeployment) -> BTreeMap<String, u32> {
    ["prompt", "completion"]
        .into_iter()
        .filter_map(|q| Some((q.to_string(), most_billed(rd, q)?.0)))
        .collect()
}

/// The refusal for a served scorer whose `by-pool` is no operator pool of
/// its record's `work-kind`, if it is not.
fn operator_pool(rd: &ResolvedDeployment, scorer: &str, by_pool: Option<&str>, remote: &Remote) -> Option<Refusal> {
    let answering: BTreeSet<&str> = rd
        .pools
        .iter()
        .filter(|p| p.runs.iter().any(|w| rd.work(w).and_then(|w| w.kind.as_deref()) == Some(remote.work_kind.as_str())))
        .map(|p| p.name.as_str())
        .collect();
    let path = format!("route.chooses-by.{scorer}.by-pool");
    let candidates = if answering.is_empty() {
        format!("no pool of '{}' runs a work of kind '{}'", rd.deployment, remote.work_kind)
    } else {
        format!(
            "{} run{} a work of kind '{}'",
            answering.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", "),
            if answering.len() == 1 { "s" } else { "" },
            remote.work_kind
        )
    };
    match by_pool {
        Some(p) if answering.contains(p) => None,
        Some(p) => Some(
            Refusal::new(
                NO_POOL_ANSWERS,
                format!("The scorer '{scorer}' is answered by a pool running '{}', and its `by-pool` is '{p}', which runs none", remote.work_kind),
                format!("an operator pool of kind '{}'", remote.work_kind),
                candidates,
                format!("Name a pool that runs a work of kind '{}' as `by-pool`, or add one (an operator pool is an ordinary pool).", remote.work_kind),
            )
            .on(path),
        ),
        None => Some(
            Refusal::new(
                NO_POOL_ANSWERS,
                format!("The scorer '{scorer}' is answered by a pool running '{}', and the route names no `by-pool` for it", remote.work_kind),
                format!("an operator pool of kind '{}'", remote.work_kind),
                candidates,
                format!("Write `by-pool: <pool>` on the scorer, naming a pool that runs a work of kind '{}'.", remote.work_kind),
            )
            .on(path),
        ),
    }
}

fn port<'a>(rd: &'a ResolvedDeployment, work: &str, direction: Direction, payload: &str) -> Option<&'a PortNode> {
    rd.work(work)?.ports.iter().find(|p| p.direction == Some(direction) && p.payload == payload)
}

fn edge_of<'a>(rd: &'a ResolvedDeployment, step: &StepNode, from: &str, to: &str) -> Option<&'a EdgeNode> {
    let pair = (step.from.clone(), step.to.clone());
    rd.edges.iter().find(|e| {
        e.family == "cut" && e.from.kind == "pool" && e.from.name == from && e.to.kind == "pool" && e.to.name == to && e.steps.contains(&pair)
    })
}

fn hops_of(rd: &ResolvedDeployment, step: &StepNode, revision: &str, pairs_within: &str, refusals: &mut Vec<Refusal>) -> Vec<Hop> {
    let pools = |w: &str| rd.work(w).map(|w| w.pools.clone()).unwrap_or_default();
    let (froms, tos) = (pools(&step.from), pools(&step.to));
    let one = froms.len() * tos.len() == 1;
    let mut out = Vec::new();
    for from in &froms {
        for to in &tos {
            let id = if one { step.id.clone() } else { format!("{}/{from}->{to}", step.id) };
            let dispatch = dispatch_of(rd, step, from, to, &id, revision, pairs_within, refusals);
            out.push(Hop {
                id,
                from_work: step.from.clone(),
                to_work: step.to.clone(),
                from_pool: from.clone(),
                to_pool: to.clone(),
                carries: step.carries.clone(),
                cadence: step.cadence.clone(),
                pairs_within: pairs_within.to_string(),
                dispatch,
                returns: step.returns.clone(),
                bills: step.bills.clone(),
                fork: None,
                join: None,
            });
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn dispatch_of(
    rd: &ResolvedDeployment,
    step: &StepNode,
    from: &str,
    to: &str,
    id: &str,
    revision: &str,
    pairs_within: &str,
    refusals: &mut Vec<Refusal>,
) -> DispatchPlan {
    if from == to {
        return DispatchPlan::Local;
    }
    let payload = step.carries.as_deref().unwrap_or(pact_loader::serving::resolved::ports::TOKENS);
    let out = port(rd, &step.from, Direction::Out, payload);
    let into = port(rd, &step.to, Direction::In, payload);
    // A port carries a state fingerprint only for a payload its engine marks
    // as its own working state.
    let state = out.is_some_and(|p| p.fingerprint.is_some()) || into.is_some_and(|p| p.fingerprint.is_some());
    let edge = edge_of(rd, step, from, to);
    if state
        && pairs_within == "fingerprint"
        && let Some(r) = across_fingerprints(rd, step, from, to, out, into)
    {
        refusals.push(r);
    }
    match edge.and_then(|e| e.protocol.as_ref()) {
        Some(p) if p.stage_contract => super::dispatch::stage_contract(revision, id),
        Some(p) => {
            let plan = super::dispatch::protocol(p);
            if let DispatchPlan::Protocol { on_producer_failure, .. } = &plan
                && on_producer_failure == "recompute"
                && !rd.pool(to).is_some_and(|p| p.can_run.contains(&step.from) || p.runs.contains(&step.from))
            {
                refusals.push(
                    Refusal::new(
                        RECOMPUTE_CANNOT_RUN,
                        format!(
                            "When '{from}' fails to answer the step {} -> {} of '{}', the hand-off protocol over '{}' has '{to}' do '{}' again, and '{to}' cannot run '{}'",
                            step.from, step.to, rd.deployment, p.connector, step.from, step.from
                        ),
                        format!("'{}' in the `can-run` of '{to}'", step.from),
                        "",
                        format!("Add '{}' to `pools.{to}.can-run` (and fit it there), or use a hand-off protocol whose `on-producer-failure` fails or aborts the consumer's request.", step.from),
                    )
                    .on(format!("pools.{to}.can-run")),
                );
            }
            plan
        }
        None => {
            if state && edge.is_some_and(|e| e.needs_completion) {
                refusals.push(
                    Refusal::new(
                        STATE_WITH_NO_PROTOCOL,
                        format!(
                            "The step {} -> {} of '{}' hands '{payload}', an engine's own working state, from '{from}' to '{to}', and nothing the resolved deployment says carries it",
                            step.from, step.to, rd.deployment
                        ),
                        "a stage contract or a `hand-off-protocol` entry both engines list",
                        "",
                        format!("Write `protocol: {payload}/<connector>` on the hand-off, naming an entry both engines list, or install the plugin that gives both the stage contract."),
                    )
                    .on(format!("route.then.{}->{}", step.from, step.to)),
                );
            }
            DispatchPlan::Local
        }
    }
}

fn across_fingerprints(
    rd: &ResolvedDeployment,
    step: &StepNode,
    from: &str,
    to: &str,
    out: Option<&PortNode>,
    into: Option<&PortNode>,
) -> Option<Refusal> {
    let path = PAIRS_WITHIN.to_string();
    let payload = step.carries.clone().unwrap_or_default();
    let unknown: Vec<String> = [out, into]
        .into_iter()
        .flatten()
        .flat_map(|p| p.unknown.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let (a, b) = (out.and_then(|p| p.fingerprint.as_deref()), into.and_then(|p| p.fingerprint.as_deref()));
    if !unknown.is_empty() || a.is_none() || b.is_none() {
        return Some(
            Refusal::new(
                KV_ACROSS_FINGERPRINTS,
                format!(
                    "The step {} -> {} of '{}' pairs a member of '{from}' with one of '{to}' by the fingerprint of the '{payload}' it hands on, and that fingerprint is not known ({})",
                    step.from,
                    step.to,
                    rd.deployment,
                    if unknown.is_empty() { "no part of it".to_string() } else { format!("unknown: {}", unknown.join(", ")) }
                ),
                "a fingerprint every part of which is known on both ends",
                "",
                "Give the pools the settings or the model facts that say the unknown parts, or leave `pairs-within` out (`revision`): members of one revision are paired only with each other.",
            )
            .on(path),
        );
    }
    (a != b).then(|| {
        Refusal::new(
            KV_ACROSS_FINGERPRINTS,
            format!(
                "The step {} -> {} of '{}' pairs a member of '{from}' with one of '{to}' by the fingerprint of the '{payload}' it hands on, and the two ends' fingerprints differ ({} against {}): no member of one is in the state a member of the other can read",
                step.from,
                step.to,
                rd.deployment,
                a.unwrap_or_default(),
                b.unwrap_or_default()
            ),
            "the same state fingerprint on both ends",
            "",
            "Make the two pools agree on what the fingerprint holds (model, engine build, connector, layout, the payload's attributes), or leave `pairs-within` out (`revision`).",
        )
        .on(path)
    })
}

/// Route-kernel words `rd` asks of the walker: `sequence` for any walked
/// step, `fork` and `width` for a step written `together:` (with a
/// `width:`), `join` and `until` for one written `waits-for:` (with an
/// `until:`), `loop` for a cycle among the walked steps; and (phase 5)
/// `let` and `warmup` for a `together:` writing them, `cancel` for a route
/// writing `stops-when:`.
pub fn kinds(rd: &ResolvedDeployment) -> BTreeSet<&'static str> {
    use super::RouteKind;
    let mut out = BTreeSet::new();
    let walked: Vec<&StepNode> = rd.route.steps.iter().filter(|s| s.walked).collect();
    if walked.is_empty() {
        return out;
    }
    out.insert(RouteKind::Sequence.word());
    for s in &walked {
        let base = format!("route.then.{}->{}.", s.from, s.to);
        let written = |rest: &str| rd.fields.iter().any(|f| f.path.starts_with(&format!("{base}{rest}")));
        if written("together") {
            out.insert(RouteKind::Fork.word());
        }
        if written("together.width") {
            out.insert(RouteKind::Width.word());
        }
        if written("waits-for") {
            out.insert(RouteKind::Join.word());
        }
        if written("waits-for.until") {
            out.insert(RouteKind::Until.word());
        }
        if written("together.let") {
            out.insert(RouteKind::Let.word());
        }
        if written("together.warmup") {
            out.insert(RouteKind::Warmup.word());
        }
    }
    if rd.fields.iter().any(|f| f.path.starts_with("route.stops-when")) {
        out.insert(RouteKind::Cancel.word());
    }
    if cycle(&walked) {
        out.insert(RouteKind::Loop.word());
    }
    out
}

/// Whether the steps' works form a cycle.
fn cycle(steps: &[&StepNode]) -> bool {
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for s in steps {
        next.entry(s.from.as_str()).or_default().push(s.to.as_str());
    }
    // Depth-first, from every work, in name order.
    fn reaches<'a>(next: &BTreeMap<&'a str, Vec<&'a str>>, from: &'a str, target: &str, seen: &mut BTreeSet<&'a str>) -> bool {
        for n in next.get(from).into_iter().flatten() {
            if *n == target {
                return true;
            }
            if seen.insert(n) && reaches(next, n, target, seen) {
                return true;
            }
        }
        false
    }
    next.keys().any(|w| reaches(&next, w, w, &mut BTreeSet::new()))
}
