//! **What decides the StormService's shape** (plan §8.3, §9): a ratio
//! pinned on both sides scales whole RoleSets (`Replica`), anything else
//! keeps one RoleSet and scales roles (`Pooled`); a unit of different
//! members is one role per member in the one object; a pool split over two
//! device classes is one role per class; a unit spanning machines is one
//! role whose `podGroupSize` is its pods, every pod started from one
//! template with the rank the target injects.
//!
//! The members and the classes are put into the resolved deployment by hand:
//! they are what `resolved::{members, assign}` produce, and this file holds
//! the renderer to them whatever the state of those producers.
//!
//! Mutations, measured (each made in `targets/aibrix.rs`, seen to fail the
//! test named, and undone):
//! - every ratio treated as having room (`pinned: false` always) →
//!   `a_ratio_pinned_on_both_sides_scales_whole_role_sets`;
//! - only the first member of a unit made a role →
//!   `a_unit_of_different_members_is_one_role_per_member`;
//! - the assignment groups ignored (one role per pool) →
//!   `a_pool_on_two_device_classes_is_one_role_per_class`;
//! - `podGroupSize` written as 1 → `a_unit_on_two_machines_is_one_role_of_two_pods`;
//! - the leader and worker launches no longer compared →
//!   `a_unit_whose_machines_start_differently_is_refused_by_name`.

mod support;

use std::path::Path;

use pact_loader::serving::resolved::{AssignmentGroup, MemberNode};
use pact_render::record::CANNOT_CARRY;
use pact_render::targets::aibrix::Aibrix;
use pact_render::{Body, Mode, RenderSet, TargetRecord};
use serde_json::{Value, json};
use support::*;

fn aibrix_record(c: &pact_loader::serving::Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "aibrix").unwrap()
}

fn render_rd(c: &pact_loader::serving::Checked, rd: &pact_render::ResolvedDeployment, lock: &pact_render::Lock) -> RenderSet {
    let req = request("aibrix", &Aibrix, aibrix_record(c), None);
    render(rd, lock, &[req], &every_piece())
}

fn spec(set: &RenderSet) -> &Value {
    match &set.targets[0].objects[0].body {
        Body::Manifest(v) => &v["spec"],
        Body::Text { .. } => panic!("a manifest"),
    }
}

fn roles(set: &RenderSet) -> Vec<Value> {
    spec(set)["template"]["spec"]["roles"].as_array().cloned().unwrap_or_default()
}

/// `examples/serving` copied, with each `(file, from, to)` replaced in it.
fn overlay(label: &str, edits: &[(&str, &str, &str)]) -> pact_loader::serving::Checked {
    let dir = fresh(label);
    copy_tree(&repo().join("examples/serving"), &dir);
    for (file, from, to) in edits {
        let p = dir.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{file} holds `{from}`");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    let c = checked(&as_utf8(Path::new(&dir)));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

#[test]
fn a_ratio_pinned_on_both_sides_scales_whole_role_sets() {
    let c = overlay(
        "aibrix-pinned",
        &[
            ("deployments/chat-b-pd/deployment.yaml", "{of: readers, to: writers, at-least: 0.25, at-most: 4}", "{of: readers, to: writers, at-least: 0.5, at-most: 0.5}"),
            ("deployments/chat-b-pd/deployment.yaml", "readers: {at-least: 1, at-most: 8", "readers: {at-least: 3, at-most: 8"),
        ],
    );
    let record = aibrix_record(&c);
    let (rd, lock) = compile(&c, "chat-b-pd");
    let set = render_rd(&c, &rd, &lock);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(spec(&set)["mode"], json!(record.spelling("scaling", "pinned", "mode").unwrap()));
    assert_eq!(spec(&set)["updateStrategy"]["type"], json!(record.spelling("scaling", "pinned", "update-strategy").unwrap()));
    // readers : writers = 1 : 2 in each RoleSet; three readers at least
    // means three RoleSets.
    let counts: Vec<(Value, Value)> = roles(&set).iter().map(|r| (r["template"]["metadata"]["labels"]["pact/pool"].clone(), r["replicas"].clone())).collect();
    assert_eq!(counts, [(json!("readers"), json!(1)), (json!("writers"), json!(2))]);
    assert_eq!(spec(&set)["replicas"], json!(3));
    assert!(t.reads.iter().any(|r| r == "replicas.ratio"), "the pinned ratio is the target's own");
    assert!(!t.carried.iter().any(|c| c.path == "replicas.ratio"));

    // The same deployment with room in its ratio is Pooled: one RoleSet,
    // each role at its pool's at-least.
    let (rd, lock) = compile(&example(), "chat-b-pd");
    let pooled = render_rd(&c, &rd, &lock);
    assert_eq!(spec(&pooled)["mode"], json!(record.spelling("scaling", "bounded", "mode").unwrap()));
    assert_eq!(spec(&pooled)["replicas"], json!(1));
}

#[test]
fn a_unit_of_different_members_is_one_role_per_member() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    let pool = rd.pools.iter_mut().find(|p| p.name == "together").unwrap();
    let runs = pool.runs.clone();
    pool.unit.members = vec![
        MemberNode {
            id: "chat-a#pool/together/unit/member/attention".into(),
            name: "attention".into(),
            runs: runs.clone(),
            pods: 1,
            devices_per_pod: 2,
            ..Default::default()
        },
        MemberNode {
            id: "chat-a#pool/together/unit/member/experts".into(),
            name: "experts".into(),
            runs,
            pods: 1,
            devices_per_pod: 4,
            ..Default::default()
        },
    ];
    let set = render_rd(&c, &rd, &lock);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.len(), 1, "the members are roles of one object, admitted and scaled as one");
    let got: Vec<(Value, Value)> = roles(&set)
        .iter()
        .map(|r| (r["name"].clone(), r["template"]["spec"]["containers"][0]["resources"]["limits"]["example.com/accelerator"].clone()))
        .collect();
    assert_eq!(got, [(json!("together-attention"), json!("2")), (json!("together-experts"), json!("4"))]);
    let units: Vec<Value> = roles(&set).iter().map(|r| r["template"]["metadata"]["labels"]["pact/unit"].clone()).collect();
    assert_eq!(units[0], units[1], "both roles are one unit");
    assert_eq!(t.ops[0].disturbs, ["chat-a#pool/together/unit"]);
}

#[test]
fn a_pool_on_two_device_classes_is_one_role_per_class() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    let mut other = rd.cluster.classes[0].clone();
    other.name = "gpu-40g".into();
    other.id = other.id.replace("gpu-80g", "gpu-40g");
    rd.cluster.classes.push(other);
    let pool = rd.pools.iter_mut().find(|p| p.name == "together").unwrap();
    pool.assignment = ["gpu-40g", "gpu-80g"]
        .iter()
        .zip([2, 1])
        .map(|(class, n)| AssignmentGroup {
            id: format!("chat-a#pool/together/assign/{class}"),
            class: (*class).to_string(),
            devices_per_member: 1,
            machines_per_member: 1,
            members_at_least: Some(n),
            ..Default::default()
        })
        .collect();
    let record = aibrix_record(&c);
    let set = render_rd(&c, &rd, &lock);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let got: Vec<(Value, Value)> = roles(&set).iter().map(|r| (r["name"].clone(), r["replicas"].clone())).collect();
    assert_eq!(got, [(json!("together-gpu-40g"), json!(2)), (json!("together-gpu-80g"), json!(1))]);
    assert_eq!(
        spec(&set)["mode"],
        json!(record.spelling("scaling", "bounded", "mode").unwrap()),
        "each class's count moves on its own"
    );
}

/// `token-engine-a` started the same way on every machine, telling them
/// apart by the rank and the leader's address (site B runs the pieces).
fn rank_parametric() -> pact_loader::serving::Checked {
    let one = r#"[serve, model.name, --port, "port:api", --node-rank, "var:node-rank", --nodes, "var:nodes", --leader, "var:leader-address", --tp, parallel.tp, --pp, parallel.pp]"#;
    overlay(
        "aibrix-two-machines",
        &[
            (
                "engines/token-engine-a.yaml",
                r#"  leader: [serve, model.name, --port, "port:api", --devices, "var:devices-per-node", --tp, parallel.tp, --pp, parallel.pp]
  workers: [serve, model.name, --headless, --node-rank, "var:node-rank", --nodes, "var:nodes", --leader, "var:leader-address", --leader-port, "port:coordination", --tp, parallel.tp, --pp, parallel.pp]"#,
                &format!("  leader: {one}\n  workers: {one}"),
            ),
        ],
    )
}

#[test]
fn a_unit_on_two_machines_is_one_role_of_two_pods() {
    let c = rank_parametric();
    let record = aibrix_record(&c);
    let (rd, lock) = compile(&c, "chat-pp2");
    let req = request("aibrix", &Aibrix, record.clone(), None);
    let set = render(&rd, &lock, &[req], &every_piece());
    let t = &set.targets[0];
    assert_eq!(t.mode, Mode::Native, "{:#?}", t.why_not);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let rs = roles(&set);
    assert_eq!(rs.len(), 1);
    assert_eq!(rs[0]["podGroupSize"], json!(2));
    assert_eq!(rs[0]["replicas"], json!(1));
    let args: Vec<String> = rs[0]["template"]["spec"]["containers"][0]["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
    let rank = record.supplies["node-rank"].reads_as.clone();
    let leader = record.supplies["leader-address"].reads_as.clone();
    assert_eq!(args, ["serve", "chat-model-c", "--port", "8000", "--node-rank", rank.as_str(), "--nodes", "2", "--leader", leader.as_str(), "--tp", "4", "--pp", "2"]);
}

#[test]
fn a_unit_whose_machines_start_differently_is_refused_by_name() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = render_rd(&c, &rd, &lock);
    let t = &set.targets[0];
    let r = t
        .refusals
        .iter()
        .find(|r| r.rule == CANNOT_CARRY && r.path.as_deref() == Some("pools.stages.unit.pods"))
        .unwrap_or_else(|| panic!("{:#?}", t.refusals));
    assert!(r.fact.contains("token-engine-a") && r.fact.contains("different arguments"), "{}", r.fact);
    // Nothing else: the leader's port is the engine's own (`port:coordination`)
    // and site B runs the pieces that carry the route.
    assert_eq!(t.refusals.len(), 1, "{:#?}", t.refusals);
}
