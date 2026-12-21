//! **What a walker build can carry** (docs/102 §6.8, §10 "the walker lacks a
//! control kind a route needs"): every member of a closed kernel a plan uses,
//! held to the `kernel-members:` a walker build's record lists
//! (`records/gateways/<w>.yaml`), kernel by kernel.
//!
//! | Kernel (`spec/kernel.yaml`) | What a plan uses |
//! |---|---|
//! | `route` | `sequence` for any hop; `fork` where one work hands on to two, `join` where two hand on to one, `loop` for a cycle among the hops; and whatever [`super::plan::kinds`] reads off the resolved deployment (`width`, `until`, a fork or join written on one step) |
//! | `dispatch` | the member of every protocol hop |
//! | `value-sources` | the source of every field set the walker makes: a protocol hop's two requests and its failure call's body, the stage contract's request |
//! | `minted` | every `minted:` value |
//! | `producer-failure` | every protocol hop's `on-producer-failure` |
//! | `apis` | the route's `api`, when it writes one |
//!
//! A kernel the record does not list is one it carries no member of. With
//! no record named there is nothing to hold the plan to, and nothing is
//! refused.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{DispatchPlan, FieldSet, RouteKind, ValueSource, WalkPlan};
use crate::Refusal;
use crate::agent::CallShape;

/// The rule every refusal of this file is under.
pub const CANNOT_CARRY: &str = "serving/a-route-the-walker-cannot-carry";

/// Kernel → the members of it `plan` uses, read off the plan alone.
pub fn uses(plan: &WalkPlan) -> BTreeMap<&'static str, BTreeSet<String>> {
    let mut out: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    let mut add = |k: &'static str, m: &str| {
        out.entry(k).or_default().insert(m.to_string());
    };
    if !plan.hops.is_empty() {
        add("route", RouteKind::Sequence.word());
    }
    let mut outs: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut ins: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for h in &plan.hops {
        outs.entry(h.from_work.as_str()).or_default().insert(h.to_work.as_str());
        ins.entry(h.to_work.as_str()).or_default().insert(h.from_work.as_str());
    }
    if outs.values().any(|t| t.len() > 1) {
        add("route", RouteKind::Fork.word());
    }
    if ins.values().any(|f| f.len() > 1) {
        add("route", RouteKind::Join.word());
    }
    if looped(&outs) {
        add("route", RouteKind::Loop.word());
    }
    let sources = |sets: &[FieldSet], add: &mut dyn FnMut(&'static str, &str)| {
        for f in sets {
            add("value-sources", f.source.word());
            if let ValueSource::Minted(m) = &f.source {
                add("minted", m);
            }
        }
    };
    for h in &plan.hops {
        match &h.dispatch {
            DispatchPlan::Local => {}
            DispatchPlan::StageContract { request, .. } => sources(request, &mut add),
            DispatchPlan::Protocol {
                member,
                producer,
                consumer,
                on_producer_failure,
                failure_call,
                ..
            } => {
                add("dispatch", member.word());
                sources(producer, &mut add);
                sources(consumer, &mut add);
                add("producer-failure", on_producer_failure);
                if let Some(call) = failure_call {
                    match &call.shape {
                        CallShape::Http { body, .. } | CallShape::HttpThenPoll { body, .. } => sources(body, &mut add),
                        _ => {}
                    }
                }
            }
        }
    }
    if let Some(api) = &plan.api {
        add("apis", api);
    }
    out
}

fn looped(next: &BTreeMap<&str, BTreeSet<&str>>) -> bool {
    fn reaches<'a>(next: &BTreeMap<&'a str, BTreeSet<&'a str>>, from: &'a str, target: &str, seen: &mut BTreeSet<&'a str>) -> bool {
        next.get(from)
            .into_iter()
            .flatten()
            .any(|n| *n == target || (seen.insert(n) && reaches(next, n, target, seen)))
    }
    next.keys().any(|w| reaches(next, w, w, &mut BTreeSet::new()))
}

/// What of `uses` the walker build `record` does not carry, as refusals
/// sorted by kernel and member.
pub fn held(uses: &BTreeMap<&'static str, BTreeSet<String>>, record: &Value, deployment: &str) -> Vec<Refusal> {
    let members = record.get("kernel-members");
    let mut out = Vec::new();
    for (kernel, used) in uses {
        let carried: BTreeSet<String> = members
            .and_then(|m| m.get(*kernel))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_string())
            .collect();
        for m in used.iter().filter(|m| !carried.contains(*m)) {
            let available = if carried.is_empty() {
                format!("the walker build lists no member of `{kernel}`")
            } else {
                format!("it lists {}", carried.iter().map(|c| format!("'{c}'")).collect::<Vec<_>>().join(", "))
            };
            out.push(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("The route of '{deployment}' needs the walker to carry '{m}' of the `{kernel}` kernel, and the walker build's record does not list it"),
                    format!("`kernel-members: {{{kernel}: [.., {m}]}}`"),
                    available,
                    format!(
                        "Run a walker build whose record lists '{m}' under `kernel-members.{kernel}`, or write the route without it."
                    ),
                )
                .on(format!("kernel-members.{kernel}")),
            );
        }
    }
    out
}

/// What of `plan` the walker build `walker_record` cannot carry, read off
/// the plan alone; empty when it carries all of it, or when no record is
/// named. `walker::carriable` is to delegate here (request S2-R2).
pub fn carriable(plan: &WalkPlan, walker_record: Option<&Value>) -> Vec<Refusal> {
    carriable_with(plan, &BTreeSet::new(), walker_record)
}

/// [`carriable`], with the route kinds read off the resolved
/// deployment too ([`super::plan::kinds`]).
pub fn carriable_with(plan: &WalkPlan, kinds: &BTreeSet<&'static str>, walker_record: Option<&Value>) -> Vec<Refusal> {
    let Some(record) = walker_record else {
        return Vec::new();
    };
    let mut used = uses(plan);
    if !kinds.is_empty() {
        used.entry("route").or_default().extend(kinds.iter().map(|k| (*k).to_string()));
    }
    held(&used, record, &plan.deployment)
}
