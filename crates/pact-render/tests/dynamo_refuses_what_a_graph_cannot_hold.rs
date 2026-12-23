//! **What a Dynamo graph cannot hold is refused by name, and what it can is
//! shaped as Dynamo takes it** (docs/102 §9.1, plan §8.2, §9 edge cases).
//! Each case is a worked example's resolved deployment (or the Dynamo record)
//! changed in one place, then rendered.
//!
//! - A kind of work Dynamo has no component type for, on an engine it spells
//!   no backend for: refused in both modes, naming the kind and the engine.
//! - A unit of members running different work: refused (a multi-node
//!   component is one leader and one worker of one engine).
//! - A setting the engine reads from a file: refused (the record gives files
//!   no place).
//! - More components than a graph holds (the record's `limits.components`).
//! - A step between two components handing on per step, not per request.
//! - Choosers spelling two router modes for one frontend.
//! - Keep-together that spreads instead of packing: left out, by name (it is
//!   best-effort).
//! - A pool on two device classes (mixed hardware): one component per class,
//!   each with its own count, read back as one unit.
//!
//! Mutations, measured (each made in `targets/dynamo/`, the test named seen to
//! fail, reverted):
//! - the work-kind spelling check never failing (in `plan`):
//!   `a_kind_and_an_engine_dynamo_does_not_spell_are_refused_by_name`;
//! - the members refusal removed: `a_unit_of_differing_members_is_refused`;
//! - the files refusal removed: `a_setting_read_from_a_file_is_refused`;
//! - the components limit read 100 higher: `more_components_than_a_graph_holds_are_refused`;
//! - the per-request test on steps inside a graph removed:
//!   `a_step_between_components_per_step_is_refused`;
//! - the router-mode conflict not refused: `two_router_modes_for_one_frontend_are_refused`;
//! - the spread check removed (every keep-together packed):
//!   `keep_together_that_spreads_is_left_out_by_name`;
//! - `components_of` ignoring the assignment groups:
//!   `a_pool_on_two_device_classes_is_one_component_per_class`.

mod dynamo_support;
mod support;

use dynamo_support::*;
use pact_loader::serving::resolved::ids::unit;
use pact_loader::serving::resolved::{AssignmentGroup, MemberNode, ResolvedDeployment};
use pact_render::record::CANNOT_CARRY;
use pact_render::{Body, Mode, RenderSet, TargetRecord};
use support::*;

fn render_rd(rd: &ResolvedDeployment, lock: &pact_render::Lock, record: TargetRecord, mode: Option<Mode>) -> RenderSet {
    let renderer = pact_render::renderer("dynamo").unwrap();
    let req = request("dynamo", renderer, record, mode);
    render(rd, lock, &[req], &profile_of(rd))
}

fn facts(set: &RenderSet) -> Vec<String> {
    target(set).refusals.iter().map(|r| r.fact.clone()).collect()
}

#[test]
fn a_kind_and_an_engine_dynamo_does_not_spell_are_refused_by_name() {
    let c = example();
    let (set, _, _) = render_on(&c, "embed-items", None);
    let t = target(&set);
    assert_eq!(t.mode, Mode::Staged, "both modes refused; the last tried is reported");
    let native = &t.why_not[0].1;
    for (mine, want) in [(native.as_slice(), "native"), (t.refusals.as_slice(), "staged")] {
        assert!(mine.iter().any(|r| r.fact.contains("no component type for work kind 'embed'")), "{want}: {mine:#?}");
        assert!(mine.iter().any(|r| r.fact.contains("no backend-framework is spelled for engine 'item-engine'")), "{want}");
    }
    // Staged has no graph for the pool: one refusal names the whole pool, not
    // one per field of it.
    let whole = t.refusals.iter().find(|r| r.path.as_deref() == Some("pools.encoders")).expect("the pool is refused whole");
    assert_eq!(whole.rule, CANNOT_CARRY);
    assert!(!t.refusals.iter().any(|r| r.path.as_deref() == Some("pools.encoders.models")));
}

#[test]
fn a_unit_of_differing_members_is_refused() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    rd.pools[0].unit.members = vec![
        MemberNode { name: "reader".into(), runs: vec!["read-prompt".into()], pods: 1, devices_per_pod: 1, ..Default::default() },
        MemberNode { name: "writer".into(), runs: vec!["write-answer".into()], pods: 1, devices_per_pod: 1, ..Default::default() },
    ];
    let set = render_rd(&rd, &lock, record_of(&c), Some(Mode::Native));
    let on: Vec<_> = target(&set).refusals.iter().filter(|r| r.path.as_deref() == Some("pools.together.unit.members")).collect();
    assert_eq!(on.len(), 1, "one refusal, the plan's: {on:#?}");
    let r = on[0];
    assert!(r.fact.contains("'reader' and 'writer'") && r.fact.contains("one leader and one worker"), "{}", r.fact);
}

#[test]
fn a_setting_read_from_a_file_is_written_in_a_config_map() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    let s = &mut rd.pools[0].engine.settings[0];
    s.into = Some("file".into());
    s.inside = Some("/etc/engine/engine.conf".into());
    let set = render_rd(&rd, &lock, record_of(&c), Some(Mode::Native));
    assert!(facts(&set).is_empty(), "{:#?}", facts(&set));
    let written = target(&set).objects.iter().any(|o| matches!(&o.body, Body::Manifest(v) if v["kind"] == "ConfigMap" && v["data"].as_object().is_some_and(|d| d.keys().any(|k| k.ends_with("engine.conf")))));
    assert!(written, "the file is an object beside the graph");
}

#[test]
fn more_components_than_a_graph_holds_are_refused() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-b-pd");
    let mut record = record_of(&c);
    record.limits.get_mut("components").unwrap().value = Some("2".into());
    let set = render_rd(&rd, &lock, record, Some(Mode::Native));
    assert!(facts(&set).iter().any(|f| f.contains("would hold 3 components")), "{:#?}", facts(&set));
}

#[test]
fn a_step_between_components_per_step_is_refused() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-b-pd");
    rd.route.steps[0].cadence = "step".into();
    let set = render_rd(&rd, &lock, record_of(&c), Some(Mode::Native));
    let r = target(&set)
        .refusals
        .iter()
        .find(|r| r.path.as_deref() == Some("route.then.read-prompt->write-answer"))
        .unwrap_or_else(|| panic!("{:#?}", facts(&set)));
    assert!(r.fact.contains("hands on per step between pools 'readers' and 'writers'"), "{}", r.fact);
}

#[test]
fn two_router_modes_for_one_frontend_are_refused() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-b-pd");
    let mut record = record_of(&c);
    record.spellings.get_mut("scorers").unwrap().get_mut("load").unwrap().insert("router-mode".into(), "least-loaded".into());
    let set = render_rd(&rd, &lock, record, Some(Mode::Native));
    assert!(facts(&set).iter().any(|f| f.contains("runs one router mode")), "{:#?}", facts(&set));
}

#[test]
fn keep_together_that_spreads_is_left_out_by_name() {
    let dir = overlay("dynamo-spread");
    pp2_tree(&dir);
    let c = checked_clean(&dir);
    let (mut rd, lock) = compile(&c, "chat-pp2");
    for f in rd.fields.iter_mut().filter(|f| f.path == "pools.stages.runs-on.keep-together.mode") {
        f.value = serde_json::json!("spread");
    }
    for g in &mut rd.pools[0].assignment {
        g.keep_together_mode = Some("spread".into());
    }
    let set = render_rd(&rd, &lock, record_of(&c), Some(Mode::Native));
    let t = target(&set);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let u = t.unrendered.iter().find(|u| u.path == "pools.stages.runs-on.keep-together.mode").expect("left out");
    assert!(u.why.contains("no way to spread"), "{}", u.why);
    assert!(component(t, 0, "stages").get("topologyConstraint").is_none());
}

#[test]
fn a_pool_on_two_device_classes_is_one_component_per_class() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    let group = |class: &str, at_least: i64| AssignmentGroup {
        id: format!("chat-a#pool/together/assign/{class}"),
        class: class.into(),
        devices_per_member: 1,
        machines_per_member: 1,
        members_at_least: Some(at_least),
        ..Default::default()
    };
    rd.pools[0].assignment = vec![group("gpu-80g", 2), group("gpu-80g-b", 1)];
    let set = render_rd(&rd, &lock, record_of(&c), Some(Mode::Native));
    let t = target(&set);
    let shape: Vec<(&str, i64)> = components(t, 0).iter().skip(1).map(|c| (c["name"].as_str().unwrap(), c["replicas"].as_i64().unwrap())).collect();
    assert_eq!(shape, [("together-gpu-80g", 2), ("together-gpu-80g-b", 1)]);
    let seen = pact_render::renderer("dynamo").unwrap().observe(&t.objects, &record_of(&c));
    assert_eq!(seen.units.len(), 1, "one unit, on two classes");
    assert_eq!(seen.units[0].unit, unit("chat-a", "together"));
    assert_eq!(seen.units[0].replicas, Some(3));
}

/// A variable the site starts every frontend with is on it; one the render
/// decides, and a key nothing reads, are refused by name.
///
/// Mutation, measured: `fixed_env` not called fails it.
#[test]
fn what_a_site_starts_its_frontends_with_is_written_or_refused() {
    let line = "    env: {router-mode: DYN_ROUTER_MODE}\n";
    let on = |text: &str| {
        let dir = overlay("dynamo-frontend");
        edit(&dir, "records/render-targets/dynamo.yaml", line, text);
        render_on(&checked_clean(&dir), "chat-b-pd", None).0
    };
    let set = on(&format!("{line}    starts-with: {{SITE_SWITCH: \"1\"}}\n"));
    assert!(facts(&set).is_empty(), "{:#?}", facts(&set));
    let env = &component(target(&set), 0, "frontend")["podTemplate"]["spec"]["containers"][0]["env"];
    assert!(env.as_array().unwrap().iter().any(|e| e["name"] == "SITE_SWITCH" && e["value"] == "1"), "{env}");

    let set = on(&format!("{line}    starts-with: {{DYN_ROUTER_MODE: random}}\n"));
    assert!(facts(&set).iter().any(|f| f.contains("'DYN_ROUTER_MODE'") && f.contains("already sets to 'kv'")), "{:#?}", facts(&set));

    let set = on("    env: {router-mode: DYN_ROUTER_MODE, no-switch: SITE_SWITCH}\n");
    assert!(facts(&set).iter().any(|f| f.contains("`spellings.frontend.env.no-switch`, which nothing reads")), "{:#?}", facts(&set));
}
