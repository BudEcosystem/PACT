//! **The Dynamo renderer's modes, refusals, co-writers and read-back**
//! (docs/102 §9.1, §6.3; plan §8.2, §5.7, §11).
//!
//! - A deployment Dynamo cannot carry natively — readers and writers on
//!   engines of two backends, where `backendFramework` is one word per graph —
//!   falls to staged: the native refusal names the fact, and what staged loses
//!   is listed (the record's sentences, and every field native read that
//!   staged leaves to the walker).
//! - Staged leans on the walker between graphs: a site that runs none is
//!   refused, naming the walker.
//! - A field that may never be left to a target's default, which no graph has
//!   a place for and no piece the site runs carries, refuses the render
//!   naming the field (a site profile without the walker: the reload of the
//!   kept conversation from its tiers).
//! - Dynamo's planner and scaling adapter are turned off by never being
//!   written, and listed; a graph read back with a planner component, or a
//!   component carrying a scaling adapter, shows that co-writer enabled.
//! - `observe(render)` gives every pool's unit at the locked revision, in the
//!   mode rendered, with its count, and every co-writer disabled.
//! - Describe honesty: the slots it writes are the record's, every slot the
//!   record lists is written by some render of the worked catalogue.
//!
//! Mutations, measured (each made, the test named seen to fail, reverted):
//! - `plan()` in native mode accepting two backends (its
//!   `by_framework.len() > 1` refusal never made):
//!   `a_deployment_dynamo_cannot_carry_natively_falls_to_staged_with_its_losses_listed`
//!   (the render stays native);
//! - steps between graphs read instead of carried by the walker
//!   (`claim_route`'s crossing test made `false`): the same test (its computed
//!   losses are gone) and `staged_without_a_walker_is_refused_naming_the_walker`;
//! - `Claims::settle` leaving a never field unrendered instead of refusing it:
//!   `a_never_field_no_graph_or_piece_carries_is_refused_when_the_site_runs_no_walker`
//!   (the harness's own refusal then names it under another rule);
//! - `w.disabled(..)` not called: the harness refuses
//!   `serving/a-co-writer-left-writing` and
//!   `the_planner_and_scaling_adapter_are_off_and_seen_on_when_turned_on` fails;
//! - `observe` never seeing a scaling adapter: the same test;
//! - `observe` reading no revision (`revision: None`):
//!   `observe_reads_every_unit_back_at_the_locked_revision`;
//! - `describe()` leaving out `graph-state`, and a slot added to the record
//!   that nothing writes: `describe_names_every_slot_written_and_every_listed_slot_is_written`.

mod dynamo_support;
mod support;

use std::collections::BTreeSet;

use dynamo_support::*;
use pact_loader::serving::resolved::ids::unit;
use pact_render::harness::THIN_PIECE;
use pact_render::record::CANNOT_CARRY;
use pact_render::{Body, CoWriterState, Mode};
use serde_json::json;
use support::*;

#[test]
fn a_deployment_dynamo_cannot_carry_natively_falls_to_staged_with_its_losses_listed() {
    let dir = overlay("dynamo-fallback");
    with_two_engines(&dir);
    let c = checked_clean(&dir);
    let (set, _, _) = render_on(&c, "chat-two", None);
    let t = target(&set);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Staged);
    let (mode, why) = &t.why_not[0];
    assert_eq!(*mode, Mode::Native);
    let fact = why.iter().find(|r| r.fact.contains("backendFramework is graph-wide")).expect("native names the backend it cannot hold");
    assert_eq!(fact.rule, CANNOT_CARRY);
    assert!(fact.fact.contains("'readers'") && fact.fact.contains("'writers'") && fact.fact.contains("spell two"), "{}", fact.fact);
    // The record's sentences, then what native read and staged leaves to the
    // walker.
    let record = record_of(&c);
    for sentence in &record.mode(Mode::Staged).unwrap().loses {
        assert!(t.loses.contains(sentence), "the record's loss {sentence:?}");
    }
    for computed in [
        "route.then.read-prompt->write-answer.carries: carried by walker",
        "hand-offs.kv.on-failure: carried by walker",
        "route.starts-at: carried by walker",
    ] {
        assert!(t.loses.iter().any(|l| l == computed), "{computed} in {:#?}", t.loses);
    }
}

#[test]
fn staged_without_a_walker_is_refused_naming_the_walker() {
    let dir = overlay("dynamo-staged-no-walker");
    with_two_engines(&dir);
    without_a_walker(&dir);
    let (set, _, _) = render_on(&checked_clean(&dir), "chat-two", Some(Mode::Staged));
    let t = target(&set);
    let thin: Vec<&str> = t.refusals.iter().filter(|r| r.rule == THIN_PIECE).filter_map(|r| r.path.as_deref()).collect();
    for path in ["route.then.read-prompt->write-answer.carries", "hand-offs.kv.on-failure"] {
        assert!(thin.contains(&path), "{path} needs the walker: {thin:?}");
    }
}

#[test]
fn a_never_field_no_graph_or_piece_carries_is_refused_when_the_site_runs_no_walker() {
    let dir = overlay("dynamo-no-walker");
    without_a_walker(&dir);
    let (set, _, _) = render_on(&checked_clean(&dir), "chat-b-pd", Some(Mode::Native));
    let t = target(&set);
    let r = t
        .refusals
        .iter()
        .find(|r| r.path.as_deref() == Some("hand-offs.reload.on-failure"))
        .unwrap_or_else(|| panic!("the reload's failure policy is refused: {:#?}", t.refusals));
    assert_eq!(r.rule, CANNOT_CARRY);
    assert!(r.fact.contains("may never be left to a target's default"), "{}", r.fact);
    assert!(r.available.contains("none of them carries it"), "{}", r.available);
    // A best-effort field the walker carried at site A is left out here, not
    // refused.
    assert!(t.unrendered.iter().any(|u| u.path == "hand-offs.reload.how"));
    assert!(!t.refusals.iter().any(|r| r.path.as_deref() == Some("hand-offs.reload.how")));
}

#[test]
fn the_planner_and_scaling_adapter_are_off_and_seen_on_when_turned_on() {
    let c = example();
    let (set, _, _) = render_on(&c, "chat-b-pd", None);
    let t = target(&set);
    let off: Vec<(&str, &str)> = t.disabled_co_writers.iter().map(|w| (w.name.as_str(), w.how.as_str())).collect();
    assert_eq!(off, [("planner", "omitted"), ("scaling-adapter", "omitted")]);
    let record = record_of(&c);
    let dynamo = pact_render::renderer("dynamo").unwrap();
    let seen = dynamo.observe(&t.objects, &record);
    assert_eq!(seen.co_writers, [("planner".to_string(), CoWriterState::Disabled), ("scaling-adapter".to_string(), CoWriterState::Disabled)]);

    let graph = t.objects.iter().position(|o| matches!(&o.body, Body::Manifest(v) if v["spec"]["components"].is_array())).unwrap();
    let mut planner = t.objects.clone();
    if let Body::Manifest(v) = &mut planner[graph].body {
        v["spec"]["components"].as_array_mut().unwrap().push(json!({"name": "planner", "type": "planner", "replicas": 1}));
    }
    let seen = dynamo.observe(&planner, &record);
    assert_eq!(seen.co_writers[0], ("planner".to_string(), CoWriterState::Enabled));
    assert_eq!(seen.co_writers[1].1, CoWriterState::Disabled);

    let mut adapter = t.objects.clone();
    if let Body::Manifest(v) = &mut adapter[graph].body {
        v["spec"]["components"][2]["scalingAdapter"] = json!({});
    }
    let seen = dynamo.observe(&adapter, &record);
    assert_eq!(seen.co_writers[1], ("scaling-adapter".to_string(), CoWriterState::Enabled));
}

/// A unit read back: its id, revision, role, mode, replicas and whether it is drained.
type SeenUnit = (String, Option<String>, Option<String>, Option<String>, Option<i64>, bool);

#[test]
fn observe_reads_every_unit_back_at_the_locked_revision() {
    let dynamo = pact_render::renderer("dynamo").unwrap();
    let c = example();
    let (set, rd, lock) = render_on(&c, "chat-b-pd", None);
    let seen = dynamo.observe(&target(&set).objects, &record_of(&c));
    let units: Vec<SeenUnit> = seen
        .units
        .iter()
        .map(|u| (u.unit.clone(), u.revision.clone(), u.role.clone(), u.mode.clone(), u.replicas, u.drained))
        .collect();
    let at = |p: &str, role: &str| (unit(&rd.deployment, p), Some(lock.short()), Some(role.to_string()), Some("native".to_string()), Some(1), false);
    assert_eq!(units, [at("readers", "prefill"), at("writers", "decode")]);
    assert!(seen.co_writers.iter().all(|(_, s)| *s == CoWriterState::Disabled));

    // A multi-node unit, read from its role templates; a staged graph.
    let dir = overlay("dynamo-observe");
    pp2_tree(&dir);
    with_two_engines(&dir);
    let c = checked_clean(&dir);
    let (set, rd, lock) = render_on(&c, "chat-pp2", None);
    let seen = dynamo.observe(&target(&set).objects, &record_of(&c));
    assert_eq!(seen.units.len(), 1);
    assert_eq!(seen.units[0].unit, unit(&rd.deployment, "stages"));
    assert_eq!(seen.units[0].revision, Some(lock.short()));
    let (set, _, _) = render_on(&c, "chat-two", None);
    let seen = dynamo.observe(&target(&set).objects, &record_of(&c));
    assert_eq!(seen.units.len(), 2);
    assert!(seen.units.iter().all(|u| u.mode.as_deref() == Some("staged")));
}

#[test]
fn describe_names_every_slot_written_and_every_listed_slot_is_written() {
    let c = example();
    let record = record_of(&c);
    let dynamo = pact_render::renderer("dynamo").unwrap();
    let described = dynamo.describe(&record).unwrap_or_else(|r| panic!("{r:#?}"));
    let described: BTreeSet<String> = described.slots.into_iter().collect();
    let listed: BTreeSet<String> = record.slots.keys().cloned().collect();
    assert_eq!(described, listed, "describe() says every slot the record lists, and no other");

    // Every render of every example (and the multi-node one, and one that
    // uses every way a line reaches a process), in each mode.
    let dir = every_line("dynamo-describe");
    pp2_tree(&dir);
    let c = checked_clean(&dir);
    let mut used: BTreeSet<String> = BTreeSet::new();
    let names: Vec<String> = c.catalogue().deployments().unwrap().keys().cloned().collect();
    for d in names {
        for mode in dynamo.modes() {
            let (set, _, _) = render_on(&c, &d, Some(*mode));
            for s in &target(&set).slots_used {
                let (who, slot) = s.split_once(':').unwrap();
                if who == "dynamo" {
                    assert!(described.contains(slot), "{d}/{}: wrote {slot}, which describe() does not say", mode.word());
                    used.insert(slot.to_string());
                } else {
                    assert_eq!(who, "kubernetes", "{s}");
                }
            }
        }
    }
    let dead: Vec<&String> = listed.difference(&used).collect();
    assert!(dead.is_empty(), "slots the record cites that nothing writes: {dead:?}");

    // A record without one slot is refused by describe(), naming it.
    let mut short = record.clone();
    short.slots.remove("component-roles");
    let refused = dynamo.describe(&short).unwrap_err();
    assert!(refused.iter().any(|r| r.fact.contains("'component-roles'")));
}
