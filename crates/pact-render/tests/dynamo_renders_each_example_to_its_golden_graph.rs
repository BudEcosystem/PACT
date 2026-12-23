//! **The Dynamo renderer** (docs/102 §9.1, plan §8.2) on the worked catalogue:
//! each example's graph held to a reviewed golden file
//! (`tests/golden/dynamo/<case>.yaml`: what the render says — mode, why not
//! another mode, losses, refusals, what thin pieces carry, what it leaves
//! out, the co-writers it turned off, the ops — then each object; blessed with
//! `PACT_BLESS=1`), and the behaviour each case exists for asserted beside it.
//!
//! - `chat-a`: one pool running prefill and decode is one aggregated
//!   component, behind a frontend whose router mode is the one the chooser
//!   spells and whose admission is the memory line.
//! - `chat-pp2`: a unit of two machines is a multi-node component — the node
//!   count, a `leader` and a `worker` role each with its own pod template, the
//!   workers started with the rank and leader address Dynamo supplies —
//!   packed inside the rack its level spells. (Overlay: the tree as
//!   requests R-S5-1 and R-S5-2 would make it; see `dynamo_support::pp2_tree`.)
//! - `chat-b-pd`: prompts and answers on two pools are a prefill and a decode
//!   component of one graph; the frontend's router weighs the two choosers it
//!   spells, a failed hand-off fails the request, and what Dynamo has no place
//!   for is carried by the site's pieces or left out by name.
//! - `chat-two` (overlay: chat-b-pd with its writers on an engine of another
//!   backend): staged, one graph per engine family.
//! - Rendering twice gives the same bytes.
//!
//! Mutations, measured (each made in `targets/dynamo/`, the test named seen
//! to fail, reverted):
//! - the frontend's router-mode variable not written (`frontend_env` inserts
//!   no `router-mode` entry): `chat_a_is_one_aggregated_component_behind_a_frontend`;
//! - a multi-node component only above two pods (`pool.unit.pods > 2` in
//!   `write_graph`): `chat_pp2_is_a_multi_node_component_with_two_roles`;
//! - the pack domain not written (the `component-pack-domain` set removed):
//!   `chat_pp2_is_a_multi_node_component_with_two_roles`;
//! - staged mode placing every pool in the first graph (`graph_of` of every
//!   pool `0` in `plan`): `chat_two_renders_one_staged_graph_per_engine_family`;
//! - a process-wide counter written into the mode annotation:
//!   `rendering_twice_gives_the_same_bytes`.

mod dynamo_support;
mod support;

use dynamo_support::*;
use pact_render::harness::CO_WRITER;
use pact_render::{Mode, Phase, Piece};
use support::*;

#[test]
fn chat_a_is_one_aggregated_component_behind_a_frontend() {
    let (set, rd, lock) = render_on(&example(), "chat-a", None);
    let t = target(&set);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Native);
    assert_eq!(t.objects.len(), 1, "one graph");
    let g = manifest(t, 0);
    assert_eq!(g["apiVersion"], "nvidia.com/v1beta1");
    assert_eq!(g["kind"], "DynamoGraphDeployment");
    assert_eq!(g["spec"]["backendFramework"], "sglang", "token-engine-a's backend, from the record");
    assert_eq!(g["metadata"]["annotations"]["pact/mode"], "native");
    assert_eq!(g["metadata"]["annotations"]["pact/revision"], lock.short().as_str());
    let names: Vec<&str> = components(t, 0).iter().filter_map(|c| c["name"].as_str()).collect();
    assert_eq!(names, ["frontend", "together"], "the frontend first, then the pool");
    let pool = component(t, 0, "together");
    assert_eq!(pool["type"], "worker", "a pool running prefill and decode is the aggregate type");
    assert_eq!(pool["replicas"], 1, "replicas are the pool's at-least");
    let main = &pool["podTemplate"]["spec"]["containers"][0];
    assert_eq!(main["name"], "main", "Dynamo needs the container called main");
    let args: Vec<&str> = main["args"].as_array().unwrap().iter().filter_map(|a| a.as_str()).collect();
    assert!(args.windows(2).any(|w| w == ["--max-running-requests", "128"]), "the setting in its engine spelling: {args:?}");
    let env = &component(t, 0, "frontend")["podTemplate"]["spec"]["containers"][0]["env"];
    let env: Vec<(String, String)> = env
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["name"].as_str().unwrap().to_string(), e["value"].as_str().unwrap().to_string()))
        .collect();
    assert!(env.contains(&("DYN_ROUTER_MODE".into(), "kv".into())), "{env:?}");
    assert!(env.contains(&("DYN_ACTIVE_DECODE_BLOCKS_THRESHOLD".into(), "0.9".into())), "admission: {env:?}");
    assert!(t.reads.iter().any(|r| r == "route.admits.memory-under"));
    assert!(t.reads.iter().any(|r| r == "route.chooses-by.load"));
    // The counts' other bounds are the controller's; the pool's unit is one.
    assert!(t.carried.iter().any(|c| c.path == "replicas.pools.together.at-most" && c.by == Piece::Controller));
    assert_eq!(
        t.ops.iter().map(|o| o.phase).collect::<Vec<_>>(),
        [Phase::Build, Phase::Verify]
    );
    assert_eq!(t.ops[0].disturbs, [pact_loader::serving::resolved::ids::unit(&rd.deployment, "together")]);
    golden("chat-a", &reviewed(&set));
}

#[test]
fn chat_pp2_is_a_multi_node_component_with_two_roles() {
    let dir = overlay("dynamo-pp2");
    pp2_tree(&dir);
    let (set, _, _) = render_on(&checked_clean(&dir), "chat-pp2", None);
    let t = target(&set);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Native);
    let g = manifest(t, 0);
    assert_eq!(g["spec"]["topologyConstraint"]["clusterTopologyName"], "site-b");
    let c = component(t, 0, "stages");
    assert_eq!(c["multinode"]["nodeCount"], 2);
    assert!(c.get("podTemplate").is_none(), "role templates and a component template exclude each other");
    assert_eq!(c["topologyConstraint"]["packDomain"], "rack", "keep-together rack, pack");
    let roles = c["roles"].as_array().unwrap();
    let shape: Vec<(&str, i64)> = roles.iter().map(|r| (r["name"].as_str().unwrap(), r["replicas"].as_i64().unwrap())).collect();
    assert_eq!(shape, [("leader", 1), ("worker", 1)]);
    let args = |i: usize| -> Vec<String> {
        roles[i]["podTemplate"]["spec"]["containers"][0]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect()
    };
    assert!(!args(0).iter().any(|a| a.contains("$(")), "the leader needs nothing supplied: {:?}", args(0));
    let worker = args(1);
    for want in ["$(DYNAMO_RANK)", "$(DYNAMO_LEADER_ADDRESS)", "29500"] {
        assert!(worker.iter().any(|a| a == want), "{want} in {worker:?}");
    }
    let probes = |i: usize| roles[i]["podTemplate"]["spec"]["containers"][0].get("readinessProbe").is_some();
    assert!(probes(0) && !probes(1), "the unit serves from its leader: its worker is not probed on the leader's port");
    assert!(t.reads.iter().any(|r| r == "pools.stages.runs-on.keep-together.level"));
    golden("chat-pp2", &reviewed(&set));
}

#[test]
fn chat_b_pd_is_a_prefill_and_a_decode_component_of_one_graph() {
    let (set, _, _) = render_on(&example(), "chat-b-pd", None);
    let t = target(&set);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Native, "pact render chat-b-pd --target dynamo is native");
    let types: Vec<(&str, &str)> = components(t, 0).iter().map(|c| (c["name"].as_str().unwrap(), c["type"].as_str().unwrap())).collect();
    assert_eq!(types, [("frontend", "frontend"), ("readers", "prefill"), ("writers", "decode")]);
    assert_eq!(manifest(t, 0)["spec"]["backendFramework"], "vllm");
    let env = &component(t, 0, "frontend")["podTemplate"]["spec"]["containers"][0]["env"];
    assert!(env.as_array().unwrap().iter().any(|e| e["name"] == "DYN_DECODE_FALLBACK" && e["value"] == "false"), "on-failure: fail");
    // Read: the step and its hand-off, inside the graph; held: what a graph
    // holds by how it runs.
    for read in [
        "route.then.read-prompt->write-answer.carries",
        "hand-offs.kv.on-failure",
        "hand-offs.kv.stale-at-most",
        "keeps.conversations.stale-at-most",
        "route.when-the-picker-is-down",
        "route.chooses-by.prefix-hit.keeps",
        "route.chooses-by.prefix-hit.weight",
        "keeps.conversations.tiers.host.holds",
    ] {
        assert!(t.reads.iter().any(|r| r == read), "{read} is read");
    }
    // Carried: what no graph has a place for and a piece the site runs can.
    for (path, by) in [
        ("route.chooses-by.kv-transfer-cost.at", Piece::Walker),
        ("keeps.conversations.kept-apart-by", Piece::Gateway),
        ("hand-offs.reload.on-failure", Piece::Walker),
        ("replicas.ratio", Piece::Controller),
        ("promises.first-reply-within", Piece::Observer),
    ] {
        assert!(t.carried.iter().any(|c| c.path == path && c.by == by), "{path} carried by {}", by.word());
    }
    // Left out, by name.
    assert!(t.unrendered.iter().any(|u| u.path == "hand-offs.kv.over"), "hand-offs.kv.over is unrendered");
    assert!(t.refusals.iter().all(|r| r.rule != CO_WRITER));
    golden("chat-b-pd", &reviewed(&set));
}

#[test]
fn chat_two_renders_one_staged_graph_per_engine_family() {
    let dir = overlay("dynamo-two");
    with_two_engines(&dir);
    let (set, _, _) = render_on(&checked_clean(&dir), "chat-two", None);
    let t = target(&set);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Staged);
    let graphs: Vec<(&str, &str)> = (0..2)
        .map(|i| (manifest(t, i)["metadata"]["name"].as_str().unwrap(), manifest(t, i)["spec"]["backendFramework"].as_str().unwrap()))
        .collect();
    assert_eq!(graphs, [("chat-two-readers", "vllm"), ("chat-two-writers", "sglang")]);
    for i in 0..2 {
        let names: Vec<&str> = components(t, i).iter().map(|c| c["type"].as_str().unwrap()).collect();
        assert_eq!(names, ["frontend", "worker"], "each graph its own frontend; a pool whose step leaves its graph is aggregated");
        assert_eq!(manifest(t, i)["metadata"]["annotations"]["pact/mode"], "staged");
        let runtime = &components(t, i)[1]["podTemplate"]["spec"]["initContainers"][0]["args"];
        assert!(!runtime.to_string().contains("--disaggregation-mode"), "registered as the aggregated worker its component is: {runtime}");
    }
    golden("chat-two", &reviewed(&set));
}

#[test]
fn rendering_twice_gives_the_same_bytes() {
    let once = render_on(&example(), "chat-b-pd", None).0;
    let twice = render_on(&example(), "chat-b-pd", None).0;
    assert_eq!(once.to_json().to_string(), twice.to_json().to_string());
    assert_eq!(reviewed(&once), reviewed(&twice));
    let dir = overlay("dynamo-twice");
    with_two_engines(&dir);
    let a = render_on(&checked_clean(&dir), "chat-two", None).0;
    let b = render_on(&checked_clean(&dir), "chat-two", None).0;
    assert_eq!(a.to_json().to_string(), b.to_json().to_string());
}
