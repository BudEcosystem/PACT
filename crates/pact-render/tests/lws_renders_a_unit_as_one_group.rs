//! **A unit renders as one LeaderWorkerSet group** (docs/102 §9.3, plan
//! §8.4): one object per pool and device-class group, `size` = pods per unit,
//! the leader and worker templates from the engine's `launch.leader` and
//! `launch.workers`, `fails-as: unit` as the record's restart policy, the
//! launch variables LWS gives a group's pods as it writes them, and what a
//! group set does not hold carried by a piece the site runs — or refused.
//!
//! The holes: a pp-2 unit written as two unrelated pods (no group, no
//! restart together); a worker started with the leader's arguments; a
//! variable LWS does not supply left as literal text; a unit of different
//! members squeezed into one worker template; the route dropped because a
//! group set has no field for it.
//!
//! `chat-pp2` renders from a copy of `examples/serving` with requests R-S5-1
//! (the leader's port is the engine's `port:coordination`) and R-S5-2 (site B
//! runs the site profile) applied; both are no-ops once the integrator has
//! applied them to the tree itself.
//!
//! Goldens: `tests/golden/lws/{chat-a,chat-pp2}.yaml`, the objects as `pact
//! render --to` writes them, the revision label written `REVISION` (it is the
//! lock's digest, which every record of the catalogue moves). Bless with
//! `PACT_BLESS=1`.
//!
//! Mutations, measured (each in `crates/pact-render/src/targets/lws.rs`):
//! - the `if pods > 1` branch always taking the one-template arm:
//!   `the_pp2_unit_renders_as_one_group_of_two_pods` fails (no leader
//!   template, the worker started as the leader);
//! - `group-size` written as `devices_per_pod`:
//!   `the_pp2_unit_renders_as_one_group_of_two_pods` fails (size 4);
//! - `unprobed_worker` returning the pool unchanged:
//!   `the_pp2_unit_renders_as_one_group_of_two_pods` fails (the worker is
//!   probed, and would never be ready);
//! - the `restart-policy` write deleted:
//!   `the_pp2_unit_renders_as_one_group_of_two_pods` fails;
//! - the loop passing `a.refusals` to `w.refuse` deleted:
//!   `a_launch_variable_lws_does_not_supply_is_refused_by_name` fails;
//! - the members check (`pool.unit.members.len() > 1 || members_written`)
//!   replaced by `false`:
//!   `a_unit_of_several_members_is_refused_for_its_one_worker_template` fails;
//! - the clock written into `group-size`:
//!   `the_same_deployment_renders_to_the_same_bytes` fails;
//! - `carrier` returning `None`:
//!   `the_route_is_carried_by_the_walker_or_refused` fails (the route is
//!   refused at a site that runs the walker).

mod support;

use std::path::Path;

use pact_loader::serving::Checked;
use pact_render::harness::{THIN_PIECE, UNRENDERABLE};
use pact_render::launch::NOT_SUPPLIED;
use pact_render::record::CANNOT_CARRY;
use pact_render::{Body, Lock, Piece, RenderSet, Rendered, ResolvedDeployment, TargetRecord, yaml};
use serde_json::Value;
use support::*;

fn lws(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "lws").expect("records/render-targets/lws.yaml")
}

/// The pieces the deployment's cluster runs, as `pact render` gives them.
fn site(rd: &ResolvedDeployment) -> Vec<Piece> {
    rd.cluster.profile.as_ref().map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect()).unwrap_or_default()
}

fn on_lws(c: &Checked, d: &str, record: TargetRecord, profile: Option<Vec<Piece>>) -> (RenderSet, Lock) {
    let (rd, lock) = compile(c, d);
    let profile = profile.unwrap_or_else(|| site(&rd));
    let r = pact_render::renderer("lws").expect("lws is built in");
    let set = render(&rd, &lock, &[request("lws", r, record, None)], &profile);
    (set, lock)
}

fn manifests(t: &Rendered) -> Vec<Value> {
    t.objects
        .iter()
        .filter_map(|o| match &o.body {
            Body::Manifest(v) => Some(v.clone()),
            Body::Text { .. } => None,
        })
        .collect()
}

/// The objects as YAML, compared with (or, under `PACT_BLESS=1`, written to)
/// `tests/golden/lws/<name>.yaml`.
fn golden(name: &str, t: &Rendered, lock: &Lock) {
    let text = yaml::emit_all(&manifests(t)).replace(&lock.short(), "REVISION");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/lws").join(format!("{name}.yaml"));
    if std::env::var_os("PACT_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} (bless with PACT_BLESS=1)", path.display()));
    assert_eq!(text, want, "{} differs; bless with PACT_BLESS=1 after reviewing", path.display());
}

/// `examples/serving` with requests R-S5-1 and R-S5-2 applied, and `edit`
/// applied after them.
fn tree(label: &str, edit: impl Fn(&Path)) -> Checked {
    let dir = fresh(label);
    copy_tree(&repo().join("examples/serving"), &dir);
    let engine = dir.join("engines/token-engine-a.yaml");
    let mut text = std::fs::read_to_string(&engine).unwrap();
    if !text.contains("port:coordination") {
        text = text.replace("\"var:leader-port\"", "\"port:coordination\"");
        text = text.replace(
            "  metrics: {number: 9400, serves: [metrics]}\n",
            "  metrics: {number: 9400, serves: [metrics]}\n  coordination: {number: 29500, serves: [control]}\n",
        );
        std::fs::write(&engine, text).unwrap();
    }
    let cluster = dir.join("clusters/site-b/cluster.yaml");
    let text = std::fs::read_to_string(&cluster).unwrap();
    if !text.lines().any(|l| l.starts_with("profile:")) {
        std::fs::write(&cluster, format!("{text}profile: site\n")).unwrap();
    }
    edit(&dir);
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn pp2_tree() -> Checked {
    tree("lws-pp2", |_| {})
}

fn at<'v>(v: &'v Value, dotted: &str) -> &'v Value {
    dotted.split('.').fold(v, |here, k| match k.parse::<usize>() {
        Ok(i) => &here[i],
        Err(_) => &here[k],
    })
}

fn args(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect()
}

#[test]
fn chat_a_renders_as_one_group_of_one_pod() {
    let c = example();
    let (set, lock) = on_lws(&c, "chat-a", lws(&c), None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.len(), 1);
    let v = &manifests(t)[0];
    assert_eq!(v["kind"], "LeaderWorkerSet");
    assert_eq!(v["apiVersion"], "leaderworkerset.x-k8s.io/v1");
    assert_eq!(at(v, "spec.leaderWorkerTemplate.size"), 1);
    assert_eq!(at(v, "spec.replicas"), 1, "replicas = at-least");
    assert!(at(v, "spec.leaderWorkerTemplate.leaderTemplate").is_null(), "one pod: the worker template is the leader's");
    let only = args(at(v, "spec.leaderWorkerTemplate.workerTemplate.spec.containers.0.args"));
    assert_eq!(&only[..2], ["serve", "chat-model-a"]);
    assert!(t.reads.contains(&"pools.together.engine".to_string()));
    assert!(
        t.carried.iter().any(|x| x.path == "replicas.pools.together.at-most" && x.by == Piece::Controller),
        "the rest of the count is the controller's"
    );
    golden("chat-a", t, &lock);
}

#[test]
fn the_pp2_unit_renders_as_one_group_of_two_pods() {
    let c = pp2_tree();
    let (set, lock) = on_lws(&c, "chat-pp2", lws(&c), None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.len(), 1, "one unit, one group set");
    let v = &manifests(t)[0];
    let group = at(v, "spec.leaderWorkerTemplate");
    assert_eq!(group["size"], 2, "size = pods per unit");
    assert_eq!(group["restartPolicy"], "RecreateGroupOnPodRestart", "fails-as: unit");
    let leader = args(at(group, "leaderTemplate.spec.containers.0.args"));
    let worker = args(at(group, "workerTemplate.spec.containers.0.args"));
    assert_eq!(leader, ["serve", "chat-model-c", "--port", "8000", "--devices", "4", "--tp", "4", "--pp", "2"]);
    for (flag, value) in [("--node-rank", "$(LWS_WORKER_INDEX)"), ("--leader", "$(LWS_LEADER_ADDRESS)"), ("--nodes", "2"), ("--leader-port", "29500"), ("--tp", "4"), ("--pp", "2")]
    {
        let i = worker.iter().position(|a| a == flag).unwrap_or_else(|| panic!("{flag} in {worker:?}"));
        assert_eq!(worker[i + 1], value, "{flag}");
    }
    for template in ["leaderTemplate", "workerTemplate"] {
        assert_eq!(at(group, &format!("{template}.spec.containers.0.resources.limits"))["example.com/accelerator"], "4");
        assert_eq!(at(group, &format!("{template}.metadata.labels"))["pact/pool"], "stages");
    }
    assert!(at(group, "leaderTemplate.spec.containers.0.readinessProbe").is_object(), "the leader serves, and is probed");
    assert!(at(group, "workerTemplate.spec.containers.0.readinessProbe").is_null(), "a headless worker answers no probe");
    assert!(t.unrendered.iter().any(|u| u.path == "pools.stages.runs-on.keep-together.level"), "{:#?}", t.unrendered);
    golden("chat-pp2", t, &lock);
}

#[test]
fn a_launch_variable_lws_does_not_supply_is_refused_by_name() {
    let c = pp2_tree();
    let mut record = lws(&c);
    record.supplies.remove("node-rank");
    let (set, _) = on_lws(&c, "chat-pp2", record, None);
    let r = set.targets[0].refusals.iter().find(|r| r.rule == NOT_SUPPLIED).expect("refused");
    assert!(r.fact.contains("'node-rank'") && r.fact.contains("records/render-targets/lws.yaml"), "{}", r.fact);
}

#[test]
fn a_unit_of_several_members_is_refused_for_its_one_worker_template() {
    let c = tree("lws-members", |dir| {
        let engine = dir.join("engines/token-engine-a.yaml");
        let text = std::fs::read_to_string(&engine).unwrap().replacen(
            "\nparallel-axes:",
            "\nunit-members:\n  readers: {source: \"the engine's manual, prompt-reading members (illustrative)\", cadence: request}\n  writers: {source: \"the engine's manual, answer-writing members (illustrative)\", cadence: step}\nparallel-axes:",
            1,
        );
        std::fs::write(&engine, text).unwrap();
        let d = dir.join("deployments/chat-pp2/deployment.yaml");
        let text = std::fs::read_to_string(&d).unwrap().replace(
            "      fails-as: unit\n",
            "      fails-as: unit\n      members:\n        readers: {runs: [read-prompt], pods: 1, devices-per-pod: 4}\n        writers: {runs: [write-answer], pods: 1, devices-per-pod: 4}\n",
        );
        std::fs::write(&d, text).unwrap();
    });
    let (set, _) = on_lws(&c, "chat-pp2", lws(&c), None);
    let t = &set.targets[0];
    let r = t.refusals.iter().find(|r| r.rule == CANNOT_CARRY).unwrap_or_else(|| panic!("{:#?}", t.refusals));
    assert!(r.fact.contains("pool 'stages'") && r.fact.contains("one worker template"), "{}", r.fact);
    assert_eq!(r.path.as_deref(), Some("pools.stages"));
    assert!(t.objects.is_empty(), "nothing is written for a refused unit");
}

#[test]
fn the_route_is_carried_by_the_walker_or_refused() {
    let c = example();
    let (set, _) = on_lws(&c, "chat-a", lws(&c), Some(every_piece()));
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let by = |path: &str| t.carried.iter().find(|x| x.path == path).map(|x| x.by);
    assert_eq!(by("route.then.read-prompt->write-answer"), Some(Piece::Walker));
    assert_eq!(by("route.when-the-picker-is-down"), Some(Piece::Walker));
    assert_eq!(by("route.admits.memory-under"), Some(Piece::Gateway), "admission is the gateway's");

    // A site that runs neither: every never field of the route is refused,
    // none is dropped.
    let (set, _) = on_lws(&c, "chat-a", lws(&c), Some(vec![]));
    let t = &set.targets[0];
    for path in ["route.then.read-prompt->write-answer", "route.answers-from", "route.when-the-picker-is-down", "route.admits.memory-under"] {
        assert!(t.refusals.iter().any(|r| r.rule == UNRENDERABLE && r.path.as_deref() == Some(path)), "{path}: {:#?}", t.refusals);
    }
    assert!(!t.refusals.iter().any(|r| r.rule == THIN_PIECE), "nothing is claimed for a piece the site does not run");
}

#[test]
fn lws_turns_off_no_co_writer_and_describes_what_it_writes() {
    let c = example();
    let record = lws(&c);
    assert!(record.co_writers.is_empty(), "LWS writes no count of its own");
    let (set, _) = on_lws(&c, "chat-b-pd", record.clone(), None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert!(t.disabled_co_writers.is_empty());
    assert_eq!(t.objects.len(), 2, "one group set per pool");

    let r = pact_render::renderer("lws").unwrap();
    let d = r.describe(&record).expect("the example record has every slot");
    assert!(d.co_writers.is_empty());
    let mut short = record.clone();
    short.slots.remove("restart-policy");
    let refused = r.describe(&short).unwrap_err();
    assert!(refused.iter().any(|x| x.fact.contains("'restart-policy'")), "{refused:#?}");
}

#[test]
fn the_same_deployment_renders_to_the_same_bytes() {
    let once = || {
        let c = pp2_tree();
        let (set, lock) = on_lws(&c, "chat-pp2", lws(&c), None);
        (serde_json::to_string(&set.to_json()).unwrap(), yaml::emit_all(&manifests(&set.targets[0])), lock.short())
    };
    assert_eq!(once(), once());
}
