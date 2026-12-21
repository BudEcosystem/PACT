//! **A unit of members is one unit** (docs/102 §4.2, §4.3, §7.6;
//! `unit.members`): a unit whose devices do different work is still one
//! failure domain, one rollout and one count, with one id
//! (`<d>#pool/<p>/unit`). Each member is a sub-node with the work it does,
//! its machines, devices and layout, and the cadence the engine's
//! `unit-members.<m>` token gives. Its members pass work to each other inside
//! it — member edges of the unit family, at their token's cadence, completed
//! inside the unit — so work handed on every layer is allowed between two
//! members of one unit and still refused between two pools. Each member's
//! layout is held to its own devices, and the unit's devices are the sum of
//! its members'.
//!
//! Fixture: `tests/trees/serving-resolved/deployments/chat-members` —
//! attention on two devices and the feed-forward layers on four, on two
//! machines kept together in a rack, handing activations on every layer.
//!
//! Mutations, measured (each in a copy of the tree, restored after):
//! - `resolved::members::members` returning nothing:
//!   `a_unit_of_two_members_is_one_unit_with_two_sub_nodes` fails;
//! - a member's cadence not read from its token (`resolved/members.rs`):
//!   `a_unit_of_two_members_is_one_unit_with_two_sub_nodes` fails;
//! - `edges::member_cadence` reading no cadence:
//!   `members_pass_work_to_each_other_inside_the_unit` fails;
//! - `edges::member_edges` never called:
//!   `members_pass_work_to_each_other_inside_the_unit` fails;
//! - the builder naming a member edge's ends as the pool
//!   (`resolved/build.rs`, `edges_of`, ignoring `Edge::members`):
//!   `members_pass_work_to_each_other_inside_the_unit` fails;
//! - `fit::layout_of_pool` skipping the members' layouts:
//!   `each_members_layout_is_held_to_its_own_devices` fails;
//! - `fit::unit_size` ignoring the members (the unit's own one machine):
//!   `a_unit_across_machines_still_needs_keeping_together` and
//!   `a_unit_of_two_members_is_one_unit_with_two_sub_nodes` fail;
//! - `resolved::check` not holding a member to `unit-members`:
//!   `a_member_the_engine_does_not_list_is_refused` fails;
//! - `resolved::check` not holding a member's `runs` to its pool's:
//!   `a_member_does_only_work_its_pool_runs` fails.
//!
//! `handing_on_every_layer_between_two_pools_is_still_refused` holds the
//! phase-1 cadence rule (`topology.rs`) beside the members: what a unit
//! allows inside it, two pools are still refused.

mod serving_support;

use serde_json::Value;
use serving_support::*;

const DEPLOYMENT: &str = "deployments/chat-members/deployment.yaml";

fn compiled(path: impl AsRef<std::path::Path>) -> Value {
    let r = compile(path);
    assert!(r.ok(), "{}", r.stderr);
    r.json()
}

#[test]
fn a_unit_of_two_members_is_one_unit_with_two_sub_nodes() {
    assert_clean(&check(tree("serving-resolved")));
    let v = compiled(tree("serving-resolved").join("deployments/chat-members"));
    let unit = &v["pools"][0]["unit"];
    assert_eq!(unit["id"], "chat-members#pool/split/unit", "one id for the whole unit");
    assert_eq!(unit["fails-as"], "unit");
    let members = unit["members"].as_array().unwrap();
    let seen: Vec<(&str, &str, u64, u64, &str)> = members
        .iter()
        .map(|m| {
            (
                m["id"].as_str().unwrap(),
                m["runs"][0].as_str().unwrap(),
                m["pods"].as_u64().unwrap(),
                m["devices-per-pod"].as_u64().unwrap(),
                m["cadence"].as_str().unwrap_or("none"),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("chat-members#pool/split/unit/member/attend", "attend", 1, 2, "layer"),
            ("chat-members#pool/split/unit/member/feed-forward", "feed-forward", 1, 4, "layer"),
        ]
    );
    assert_eq!(members[0]["parallel"]["tp"], 2);
    assert_eq!(members[1]["parallel"]["ep"], 4);
    let tokens: Vec<&str> = v["pools"][0]["engine"]["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["section"] == "unit-members")
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tokens, ["attend", "feed-forward"], "each member's token, resolved under the key");
    // One unit, one count, one group: the sum of the members' devices.
    let group = &v["pools"][0]["assignment"][0];
    assert_eq!(group["devices-per-member"], 6);
    assert_eq!(group["machines-per-member"], 2);
}

#[test]
fn members_pass_work_to_each_other_inside_the_unit() {
    let v = compiled(tree("serving-resolved").join("deployments/chat-members"));
    let members: Vec<&Value> = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["family"] == "unit" && e["cadence"] == "layer")
        .collect();
    assert_eq!(members.len(), 2, "attention to the feed-forward layers and back: {members:?}");
    for e in &members {
        assert_eq!(e["strength"], "does");
        // Each end is a member of the one pool, named `<pool>/<member>`.
        assert_eq!(e["from"]["kind"], "member", "{e}");
        assert_eq!(e["to"]["kind"], "member", "{e}");
        assert!(e["from"]["name"].as_str().unwrap().starts_with("split/"), "{e}");
        assert!(e["to"]["name"].as_str().unwrap().starts_with("split/"), "inside the one pool: {e}");
        assert_ne!(e["from"]["name"], e["to"]["name"], "between two members: {e}");
        let completion = e["completion"]["record-default"].as_str().unwrap();
        assert!(completion.contains("unit-members.") && completion.contains("inside one unit"), "{completion}");
    }
    assert!(
        members.iter().any(|e| e["payload"] == "activations"),
        "what the route step between their works carries"
    );
    // The axes of each member are unit edges too, completed by the record.
    let axes: Vec<&str> = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["family"] == "unit" && e["cadence"].is_null())
        .map(|e| e["payload"].as_str().unwrap())
        .collect();
    assert_eq!(axes, ["ep", "tp"]);
}

#[test]
fn handing_on_every_layer_between_two_pools_is_still_refused() {
    let dst = fresh("two-pools");
    copy_tree(&tree("serving-resolved"), &dst);
    let path = dst.join(DEPLOYMENT);
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text.find("pools:\n").unwrap();
    let end = text.find("route:\n").unwrap();
    let two = "pools:\n  attention:\n    engine: token-engine\n    can-run: [attend]\n    runs: [attend]\n    models: [chat-model-a]\n    unit: {devices-per-pod: 2, parallel: {tp: 2}}\n    runs-on: {devices: [{class: gpu-a}]}\n  feeding:\n    engine: token-engine\n    can-run: [feed-forward]\n    runs: [feed-forward]\n    models: [chat-model-a]\n    unit: {devices-per-pod: 4, parallel: {ep: 4}}\n    runs-on: {devices: [{class: gpu-a}]}\n";
    let replaced = format!("{}{two}{}", &text[..start], &text[end..])
        .replace("    split: {at-least: 1, at-most: 2, follows: queue-depth}", "    attention: {at-least: 1, at-most: 2, follows: queue-depth}\n    feeding: {at-least: 1, at-most: 2, follows: queue-depth}");
    std::fs::write(&path, replaced).unwrap();
    let out = check(&dst);
    assert_refused(&out, "serving/pools-joined-below-request-cadence");
}

#[test]
fn each_members_layout_is_held_to_its_own_devices() {
    let short = edited(
        "serving-resolved",
        DEPLOYMENT,
        "{runs: [feed-forward], devices-per-pod: 4, parallel: {ep: 4}}",
        "{runs: [feed-forward], devices-per-pod: 2, parallel: {ep: 4}}",
    );
    let out = check(&short);
    assert_refused(&out, "serving/a-layout-that-does-not-fill-its-unit");
    assert!(out.stdout.contains("members.feed-forward.parallel"), "{}", out.stdout);
}

#[test]
fn a_unit_across_machines_still_needs_keeping_together() {
    let loose = edited("serving-resolved", DEPLOYMENT, "\n      keep-together: {level: rack}", "");
    let out = check(&loose);
    assert_refused(&out, "serving/a-unit-across-nodes-with-nothing-keeping-it-together");
}

#[test]
fn a_member_the_engine_does_not_list_is_refused() {
    let renamed = edited_all(
        "serving-resolved",
        &[(DEPLOYMENT, "        attend: {runs: [attend]", "        attention: {runs: [attend]")],
    );
    let out = check(&renamed);
    assert_refused(&out, "serving/an-engine-that-cannot");
    assert!(out.stdout.contains("'attention'") && out.stdout.contains("unit-members"), "{}", out.stdout);
}

#[test]
fn a_member_does_only_work_its_pool_runs() {
    let strayed = edited(
        "serving-resolved",
        DEPLOYMENT,
        "attend: {runs: [attend], devices-per-pod: 2",
        "attend: {runs: [attend, write-output], devices-per-pod: 2",
    );
    let strayed = {
        let p = std::path::Path::new(&strayed).join(DEPLOYMENT);
        let t = std::fs::read_to_string(&p).unwrap().replace(
            "work:\n",
            "work:\n  write-output: {kind: write-output, counted-in: tokens, hands-on-every: step}\n",
        );
        std::fs::write(&p, t).unwrap();
        strayed
    };
    let out = check(&strayed);
    assert!(out.count("serving/a-pool-runs-what-it-cannot") >= 1, "{}", out.stdout);
    assert!(out.stdout.contains("The member 'attend' of pool 'split' runs 'write-output'"), "{}", out.stdout);
}
