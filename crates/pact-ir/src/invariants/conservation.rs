//! **Conservation across every lowering** (docs/102 §7.4): V14, origin
//! labels; V15, meters (S6).
//!
//! | Invariant | Holds when | Refusal |
//! |---|---|---|
//! | V14 | every origin label the `from` node's outputs carry (`Node::origin`) is carried by EVERY node that answers for the lowering ([`Lowering::answering`]: its `answered_by`, or every node of `to` when it names none — never one sibling's label standing in for the node that answers): the label `Lowering::origin` maps it to, or, where the map does not name it, the label itself | `ir/an-origin-label-lost-in-lowering` |
//! | V15 | every ceiling the `from` node answers to is a key of `Lowering::meters`, or one the lowering says the agent keeps counting ([`Lowering::agent_counts`], structured — never read from prose). What `from` answers to: at L0, its [`CEILINGS_ATTR`] attribute (an agent's node), or for a loop stage the ceilings of the agents whose loop it is a step of (the agent's `limits:` words of `spec/serving-ir.yaml` `ceilings:`); below L0, every ceiling a lowering INTO `from` meters ([`required`]) — so a meter is carried down the whole chain, L0 → L1 → L2 → L3 → L4 → L5 → L6, and dropped nowhere. And where a fork realises a lowering from L0 (a served loop: a `control: fork` hyperedge among or pinning `to`), the meter is one the fork, or a realising node, lists as reported for every attempt ([`PER_ATTEMPT_ATTR`], the walker's `ForkPlan::per_attempt` laid on by [`crate::pushdown::annotate`]) | `ir/a-meter-lost-in-lowering` |
//!
//! A lowering whose `from` holds no origin label and no ceiling conserves
//! nothing and is not refused: the invariants bind where there is something
//! to keep (a served loop's lowering, docs/102 §5.4 (9)). Refusals are sorted
//! by lowering id, then label or word.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::Refusal;
use crate::ir::{A_METER_LOST_IN_LOWERING, AN_ORIGIN_LABEL_LOST_IN_LOWERING, Control, EdgeKind, Ir, Level, Lowering};
use crate::pushdown::{CEILINGS_ATTR, PER_ATTEMPT_ATTR};

pub fn check(ir: &Ir) -> Vec<Refusal> {
    let mut lowerings: Vec<&Lowering> = ir.lowerings.iter().collect();
    lowerings.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = Vec::new();
    for l in lowerings {
        out.extend(origin(ir, l));
        out.extend(meters(ir, l));
    }
    out
}

/// V14 over one lowering.
pub fn origin(ir: &Ir, l: &Lowering) -> Vec<Refusal> {
    let Some(from) = ir.node(&l.from) else {
        return Vec::new();
    };
    // The labels EVERY answering node carries: a label one sibling carries
    // does not stand in for the node whose outputs are the answer.
    let answering: Vec<&crate::ir::Node> = l.answering().into_iter().filter_map(|id| ir.node(id)).collect();
    let carried: BTreeSet<&str> = match answering.split_first() {
        None => BTreeSet::new(),
        Some((first, rest)) => first
            .origin
            .iter()
            .map(String::as_str)
            .filter(|label| rest.iter().all(|n| n.origin.iter().any(|o| o == label)))
            .collect(),
    };
    let shown_to: Vec<String> = l.answering().into_iter().cloned().collect();
    let mut labels: Vec<&String> = from.origin.iter().collect();
    labels.sort();
    labels.dedup();
    labels
        .into_iter()
        .filter_map(|label| {
            let wanted = l.origin.get(label).unwrap_or(label);
            if carried.contains(wanted.as_str()) {
                return None;
            }
            let how = match l.origin.get(label) {
                Some(to) => format!("its origin map says the realising outputs carry '{to}'"),
                None => "its origin map does not name it".to_string(),
            };
            Some(
                Refusal::new(
                    AN_ORIGIN_LABEL_LOST_IN_LOWERING,
                    format!(
                        "The outputs of '{}' carry the origin label '{label}', and no output of what realises it in the lowering '{}' carries '{wanted}' ({how})",
                        l.from, l.id
                    ),
                    format!("the answer of {} carrying '{wanted}'", quoted(&shown_to)),
                    if carried.is_empty() {
                        "they carry no origin label".to_string()
                    } else {
                        format!("they carry {}", carried.iter().map(|c| format!("'{c}'")).collect::<Vec<_>>().join(", "))
                    },
                    format!("Map '{label}' in the rewrite's `origin:` to the label the served form's answer carries, and have the realising work carry it."),
                )
                .on(format!("lowerings.{}.origin", l.id)),
            )
        })
        .collect()
}

/// The ceilings `from` holds: its own [`CEILINGS_ATTR`] (an agent's L0
/// node); for an L0 loop stage (`loops.<loop>.steps.<stage>`) with none,
/// those of every L0 agent whose `loop` is that loop (the agents whose loop
/// the stage is a step of). Only the words count here.
fn ceilings_of(ir: &Ir, from: &crate::ir::Node) -> Vec<String> {
    let words = |n: &crate::ir::Node| -> Vec<String> {
        n.attrs.get(CEILINGS_ATTR).and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default()
    };
    let own = words(from);
    if !own.is_empty() || from.level != Level::L0 {
        return own;
    }
    let path = from
        .provenance
        .reference
        .as_ref()
        .map(|r| r.path.clone())
        .or_else(|| from.id.split_once('#').map(|(_, p)| p.to_string()))
        .unwrap_or_default();
    let Some(loop_name) = path.strip_prefix("loops.").and_then(|rest| rest.split_once(".steps.")).map(|(l, _)| l.to_string()) else {
        return Vec::new();
    };
    let mut out: BTreeSet<String> = BTreeSet::new();
    for agent in ir.nodes.iter().filter(|n| n.level == Level::L0 && n.attrs.get("loop").and_then(Value::as_str) == Some(loop_name.as_str())) {
        out.extend(words(agent));
    }
    out.into_iter().collect()
}

/// Whether the lowering says the agent keeps counting `word` itself (S2-R3:
/// a ceiling no route bills, `tool-calls-at-most`, is left out of `meters`
/// and listed in `agent_counts`, structured).
fn counted_by_the_agent(l: &Lowering, word: &str) -> bool {
    l.agent_counts.iter().any(|w| w == word)
}

/// The ceilings a lowering from `from` must carry: at L0, those `from`
/// answers to ([`ceilings_of`]); below it, every ceiling a lowering into
/// `from` meters (the keys of its `meters`), so what was metered above is
/// metered all the way down. Sorted, once each.
pub fn required(ir: &Ir, from: &crate::ir::Node) -> Vec<String> {
    let mut out: BTreeSet<String> = if from.level == Level::L0 { ceilings_of(ir, from).into_iter().collect() } else { BTreeSet::new() };
    for into in ir.lowerings.iter().filter(|l| l.to.contains(&from.id)) {
        out.extend(into.meters.keys().cloned());
    }
    out.into_iter().collect()
}

/// The fork hyperedges realising `l`: a `to` that is one, or one pinning a
/// node of `to`.
fn forks_of<'a>(ir: &'a Ir, l: &Lowering) -> Vec<&'a crate::ir::Hyperedge> {
    ir.hyperedges
        .iter()
        .filter(|h| h.kind == EdgeKind::Control && h.control == Some(Control::Fork))
        .filter(|h| l.to.contains(&h.id) || h.pinned().iter().any(|p| l.to.iter().any(|t| t == p)))
        .collect()
}

/// V15 over one lowering: every ceiling of its `from` is a key of
/// `meters` (or one the lowering says the agent keeps counting), and, where
/// a fork realises it, a meter the fork reports for every attempt.
pub fn meters(ir: &Ir, l: &Lowering) -> Vec<Refusal> {
    let Some(from) = ir.node(&l.from) else {
        return Vec::new();
    };
    let known = crate::ir::ceilings();
    let mut words: Vec<String> = required(ir, from).into_iter().filter(|w| known.contains_key(w.as_str())).collect();
    words.sort();
    if words.is_empty() {
        return Vec::new();
    }
    // Per attempt only where a fork serves an L0 stage: a plain call onto a
    // route that forks inside is billed per request.
    let forks = if from.level == Level::L0 { forks_of(ir, l) } else { Vec::new() };
    let forked = !forks.is_empty();
    let attrs = l
        .to
        .iter()
        .filter_map(|id| ir.node(id).map(|n| &n.attrs).or_else(|| ir.hyperedge(id).map(|h| &h.attrs)))
        .chain(forks.iter().map(|h| &h.attrs));
    let reported: BTreeSet<String> = attrs
        .filter_map(|attrs| attrs.get(PER_ATTEMPT_ATTR).and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    words
        .into_iter()
        .filter_map(|word| {
            if counted_by_the_agent(l, &word) {
                return None;
            }
            let meter = l.meters.get(&word);
            if meter.is_some_and(|m| !forked || reported.contains(m)) {
                return None;
            }
            let fact = match meter {
                None => format!(
                    "'{}' answers to the ceiling '{word}', and the lowering '{}' names no meter for it, so the form it is lowered to never counts it",
                    l.from, l.id
                ),
                Some(m) => format!(
                    "'{}' answers to the ceiling '{word}', which the lowering '{}' counts in '{m}', and the fork realising it does not report '{m}' for every attempt",
                    l.from, l.id
                ),
            };
            let meter_word = known.get(word.as_str()).cloned().unwrap_or_default();
            Some(
                Refusal::new(
                    A_METER_LOST_IN_LOWERING,
                    fact,
                    format!("'{word}' counted per attempt in '{meter_word}'"),
                    if reported.is_empty() {
                        "the served form reports no meter per attempt".to_string()
                    } else {
                        format!("it reports {} per attempt", reported.iter().map(|r| format!("'{r}'")).collect::<Vec<_>>().join(", "))
                    },
                    format!(
                        "Name the meter in the rewrite's `meters:` (`{word}: {meter_word}`) and bill each attempt's usage on a step inside the fork (`bills: completion`), or leave the loop to the agent."
                    ),
                )
                .on(format!("lowerings.{}.meters.{word}", l.id)),
            )
        })
        .collect()
}

fn quoted(ids: &[String]) -> String {
    let mut ids: Vec<&String> = ids.iter().collect();
    ids.sort();
    ids.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Obligation;
    use crate::testing::IrBuilder;
    use serde_json::json;

    const STAGE: &str = "ws@ws#loops.three-tries.steps.attempt";
    const AGENT: &str = "ws@ws#agents.solver";
    const FORK: &str = "votes#route/then/read-prompt->attempt/together";

    fn served(meters: &[(&str, &str)], origin_map: &[(&str, &str)], per_attempt: &[&str], answer_origin: &[&str]) -> Ir {
        IrBuilder::new("votes")
            .node(AGENT, Level::L0, "actor.model")
            .attr(AGENT, "loop", json!("three-tries"))
            .attr(AGENT, CEILINGS_ATTR, json!({"tokens-at-most": 6000, "steps-at-most": 4, "first-reply-within": "1s"}))
            .node(STAGE, Level::L0, "flow.ask")
            .origin(STAGE, &["model"])
            .node("votes#work/attempt", Level::L3, "flow.ask")
            .node("votes#work/vote", Level::L3, "flow.ask")
            .origin("votes#work/vote", answer_origin)
            .control(FORK, Control::Fork, &[("from", &["votes#work/read-prompt"]), ("to", &["votes#work/attempt"])])
            .edge_attr(FORK, PER_ATTEMPT_ATTR, json!(per_attempt))
            .lower("served", STAGE, &["votes#work/attempt", "votes#work/vote"], Obligation::Approximate)
            .conserves("served", meters, origin_map)
            .answered_by("served", &["votes#work/vote"])
            .build()
    }

    fn rules(ir: &Ir) -> Vec<&'static str> {
        check(ir).iter().map(|r| r.rule).collect()
    }

    /// Mutation, measured: skipping the per-attempt test (`meter.is_some()`
    /// alone) fails the `lost` line; reading only the stage's own ceilings
    /// (not its agents') fails the `unmapped` line; dropping the origin map
    /// lookup fails the `relabelled` line.
    #[test]
    fn a_served_loop_keeps_its_meters_and_its_origin() {
        let all = [("tokens-at-most", "tokens"), ("steps-at-most", "attempts")];
        assert_eq!(check(&served(&all, &[("model", "model")], &["attempts", "tokens"], &["model"])), Vec::new());

        let lost = served(&all, &[("model", "model")], &["attempts"], &["model"]);
        let r = check(&lost);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].rule, A_METER_LOST_IN_LOWERING);
        assert!(r[0].fact.contains("tokens-at-most"), "{}", r[0].fact);

        let unmapped = served(&[("steps-at-most", "attempts")], &[("model", "model")], &["attempts", "tokens"], &["model"]);
        assert_eq!(rules(&unmapped), [A_METER_LOST_IN_LOWERING]);

        let relabelled = served(&all, &[("model", "served-model")], &["attempts", "tokens"], &["model"]);
        assert_eq!(rules(&relabelled), [AN_ORIGIN_LABEL_LOST_IN_LOWERING]);

        // A label carried unchanged, with no map, propagates.
        assert_eq!(check(&served(&all, &[], &["attempts", "tokens"], &["model"])), Vec::new());
    }

    /// V14 is held on the node that answers, never on a sibling: the
    /// attempts carry `model`, the vote that answers carries nothing, and
    /// the lowering is refused; with no `answered_by`, every node realising
    /// it must carry the label. Mutation, measured: taking the union of the
    /// labels of `to` (the review's probe) passes both IRs and fails this.
    #[test]
    fn the_label_is_held_on_the_node_that_answers() {
        let all = [("tokens-at-most", "tokens"), ("steps-at-most", "attempts")];
        let mut ir = served(&all, &[], &["attempts", "tokens"], &[]);
        ir.nodes.iter_mut().filter(|n| n.id == "votes#work/attempt").for_each(|n| n.origin = vec!["model".into()]);
        assert_eq!(rules(&ir), [AN_ORIGIN_LABEL_LOST_IN_LOWERING], "the answering vote carries no label");
        ir.lowerings.iter_mut().for_each(|l| l.answered_by.clear());
        assert_eq!(rules(&ir), [AN_ORIGIN_LABEL_LOST_IN_LOWERING], "every realising node must carry it");
    }

    /// V15 is held on every lowering, not only those out of L0: a meter the
    /// agent's lowering onto its call names must be named by the call's
    /// lowering onto the route, and so on down. Mutation, measured: reading
    /// only L0 ceilings (the review's probe: agent → call → route with the
    /// route's meters empty passed) fails this.
    #[test]
    fn a_meter_is_carried_down_the_whole_chain() {
        let call = "ws@ws#call/solver/m";
        let chain = |route_meters: &[(&str, &str)]| {
            let mut ir = IrBuilder::new("votes")
                .node(AGENT, Level::L0, "actor.model")
                .attr(AGENT, CEILINGS_ATTR, json!({"tokens-at-most": 6000}))
                .node(call, Level::L1, "flow.ask")
                .node("votes#route", Level::L2, "flow.ask")
                .lower("agent", AGENT, &[call], Obligation::Exact)
                .conserves("agent", &[("tokens-at-most", "tokens")], &[])
                .lower("call", call, &["votes#route"], Obligation::Exact)
                .build();
            if let Some(l) = ir.lowerings.iter_mut().find(|l| l.id == "call") {
                l.meters = route_meters.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect();
            }
            ir
        };
        assert_eq!(rules(&chain(&[])), [A_METER_LOST_IN_LOWERING], "the call's lowering drops the agent's meter");
        assert_eq!(check(&chain(&[("tokens-at-most", "tokens")])), Vec::new());
    }

    /// An agent's lowering onto its call, and the call's onto a route that
    /// does not fork: the meters must be there, and nothing is per attempt;
    /// a ceiling the lowering says the agent keeps counting needs no meter
    /// (S2-R3). Mutation, measured: asking a per-attempt meter of every
    /// lowering fails the first assertion; ignoring `agent_counts` fails the
    /// second.
    #[test]
    fn a_lowering_with_no_fork_needs_only_its_meters() {
        let ir = |meters: &[(&str, &str)], counts: &[&str]| {
            let mut l = Lowering::new("call", AGENT, vec!["ws@ws#call/solver/m".into()], Obligation::Exact);
            l.meters = meters.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect();
            l.agent_counts = counts.iter().map(|a| (*a).to_string()).collect();
            IrBuilder::new("votes")
                .node(AGENT, Level::L0, "actor.model")
                .attr(AGENT, CEILINGS_ATTR, json!({"tokens-at-most": 6000, "tool-calls-at-most": 4}))
                .node("ws@ws#call/solver/m", Level::L1, "flow.ask")
                .lowering_with(l)
                .build()
        };
        assert_eq!(check(&ir(&[("tokens-at-most", "tokens"), ("tool-calls-at-most", "tool-calls")], &[])), Vec::new());
        assert_eq!(check(&ir(&[("tokens-at-most", "tokens")], &["tool-calls-at-most"])), Vec::new());
        assert_eq!(rules(&ir(&[("tokens-at-most", "tokens")], &[])), [A_METER_LOST_IN_LOWERING]);
    }
}
