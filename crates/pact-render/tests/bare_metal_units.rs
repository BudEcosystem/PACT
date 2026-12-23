//! **The bare-metal renderer** (docs/102 §6.7, §9.3; plan §8.6): every
//! process placed on a probed machine first-fit by name, one service unit and
//! one environment file per placed instance, the ranks of one unit bound to
//! each other, CPU affinity where the record spells it, and an endpoints file
//! with the probed addresses.
//!
//! Mutations, measured (each made in `targets/bare_metal.rs`, seen to fail
//! the test named, and undone; the runner is NOTES/work-s7/mutate.py):
//! - the machines walked in the order they are listed, not by name; and a
//!   machine's devices never held (`taken` not added to):
//!   `processes_are_placed_first_fit_by_machine_name_holding_device_counts`;
//! - the check for an empty `machines:` disabled:
//!   `with_no_probed_machines_the_render_is_refused_naming_probed_yaml`;
//! - the `BindsTo=` lines dropped; `After=` written for the leader instead
//!   of the workers; the leader's address taken from the instance's own
//!   machine: `a_unit_of_members_binds_its_ranks_into_one_failure_domain`;
//! - `affinity` giving every instance the whole machine:
//!   `a_cpu_only_cluster_renders_with_each_instance_held_to_its_cores`;
//! - the tuned check in `account` disabled:
//!   `the_edge_profile_leaves_the_count_unrendered_and_refuses_only_a_tuned_never_field`;
//! - `observe_text` keyed by the pool label rather than the unit's:
//!   `observe_reads_every_unit_back_at_the_locked_revision`;
//! - a per-render counter written into the revision label (as a clock
//!   would be): `a_render_is_byte_identical_every_time`.

mod support;

use pact_loader::serving::resolved::{MemberNode, ResolvedDeployment, ids};
use pact_loader::serving::{Checked, lock::Lock};
use pact_render::harness::THIN_PIECE;
use pact_render::record::SlotAlt;
use pact_render::targets::bare_metal::NO_MACHINE;
use pact_render::{Body, Mode, Piece, RenderSet, Renderer, Request, TargetRecord};
use support::*;

fn bare_metal() -> &'static dyn Renderer {
    pact_render::renderer("bare-metal").expect("the bare-metal renderer is built in")
}

fn record_of(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "bare-metal").expect("records/render-targets/bare-metal.yaml")
}

fn profile_of(rd: &ResolvedDeployment) -> Vec<Piece> {
    rd.cluster
        .profile
        .as_ref()
        .map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect())
        .unwrap_or_default()
}

fn run(rd: &ResolvedDeployment, lock: &Lock, record: TargetRecord) -> RenderSet {
    let req = Request {
        target: "bare-metal".to_string(),
        renderer: bare_metal(),
        record,
        substrate: None,
        mode: Some(Mode::Native),
    };
    render(rd, lock, &[req], &profile_of(rd))
}

fn texts(set: &RenderSet) -> Vec<(String, String)> {
    set.targets[0]
        .objects
        .iter()
        .map(|o| {
            let body = match &o.body {
                Body::Text { text, .. } => text.clone(),
                Body::Manifest(v) => pact_render::yaml::emit(v),
            };
            (o.file.clone(), body)
        })
        .collect()
}

fn text_of(set: &RenderSet, file: &str) -> String {
    texts(set)
        .into_iter()
        .find(|(f, _)| f == file)
        .unwrap_or_else(|| panic!("no object {file} in {:?}", texts(set).iter().map(|x| x.0.clone()).collect::<Vec<_>>()))
        .1
}

fn files(set: &RenderSet) -> Vec<String> {
    texts(set).into_iter().map(|x| x.0).collect()
}

fn refusals(set: &RenderSet) -> Vec<String> {
    set.targets.iter().flat_map(|t| t.refusals.iter().map(|r| format!("{}: {}", r.rule, r.message()))).collect()
}

fn shown(set: &RenderSet, lock: &Lock) -> String {
    let mut out = String::new();
    for (file, body) in texts(set) {
        out.push_str(&format!("=== {file}\n{body}"));
    }
    out.replace(&lock.short(), "<revision>")
}

fn golden(rel: &str, text: &str) {
    let path = repo().join("crates/pact-render/tests/golden").join(rel);
    if std::env::var("PACT_BLESS").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no golden file {}; bless it with PACT_BLESS=1", path.display()));
    assert_eq!(text, want, "the render differs from {}; review, then bless with PACT_BLESS=1", path.display());
}

/// A copy of the worked catalogue with `files` written over it, and what
/// checking it says.
fn overlay_said(label: &str, files: &[(&str, &str)], edits: &[(&str, &str, &str)]) -> Checked {
    let dir = fresh(label);
    copy_tree(&repo().join("examples/serving"), &dir);
    for (path, text) in files {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    for (path, from, to) in edits {
        let p = dir.join(path);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{path} holds {from}");
        std::fs::write(&p, text.replace(from, to)).unwrap();
    }
    checked(&as_utf8(&dir))
}

/// [`overlay_said`], which must check clean.
fn overlay(label: &str, files: &[(&str, &str)], edits: &[(&str, &str, &str)]) -> Checked {
    let c = overlay_said(label, files, edits);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

#[test]
fn chat_a_is_one_unit_one_environment_file_and_an_endpoint_on_the_first_machine() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-a");
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    assert_eq!(files(&set), ["machine-01/chat-a-together.env", "machine-01/chat-a-together.service", "chat-a-endpoints.yaml"]);
    let unit = text_of(&set, "machine-01/chat-a-together.service");
    assert!(unit.lines().any(|l| l == "EnvironmentFile=/etc/pact/chat-a-together.env"), "{unit}");
    assert!(unit.lines().any(|l| l.starts_with("ExecStart=") && l.contains(" serve chat-model-a --port 8000 --devices 1 ")), "{unit}");
    assert!(!unit.contains("BindsTo="), "a unit of one machine binds to nothing: {unit}");
    let endpoints = text_of(&set, "chat-a-endpoints.yaml");
    assert!(endpoints.contains("\"address\": \"10.0.0.11\"") && endpoints.contains("\"port\": \"8000\""), "{endpoints}");
    golden("bare_metal/chat-a.txt", &shown(&set, &lock));
}

#[test]
fn with_no_probed_machines_the_render_is_refused_naming_probed_yaml() {
    let c = site_b_unprobed();
    let (rd, lock) = compile(&c, "chat-pp2");
    assert!(rd.cluster.machines.is_empty(), "site B has no probed machines");
    let set = run(&rd, &lock, record_of(&c));
    let r = set.targets[0]
        .refusals
        .iter()
        .find(|r| r.rule == NO_MACHINE)
        .unwrap_or_else(|| panic!("{:#?}", refusals(&set)));
    assert!(r.fact.contains("clusters/site-b/probed.yaml"), "{}", r.message());
    assert!(r.action.contains("probed.yaml"), "{}", r.action);
}

/// Fix the count of chat-a's pool at `n`, in its bounds and in every group
/// of its assignment (which splits `at-least` over its classes).
fn count(rd: &mut ResolvedDeployment, n: i64) {
    let pool = &mut rd.pools[0];
    pool.replicas.as_mut().unwrap().at_least = Some(n);
    for g in &mut pool.assignment {
        g.members_at_least = Some(n);
    }
}

#[test]
fn processes_are_placed_first_fit_by_machine_name_holding_device_counts() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    // Three replicas of four devices each, the machines listed backwards:
    // two would fit machine-01's devices, but each listens on the engine's
    // ports on its machine's own network, so each takes a machine of its
    // own, in name order.
    rd.cluster.machines.reverse();
    rd.pools[0].unit.devices_per_pod = 4;
    count(&mut rd, 3);
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    let units: Vec<String> = files(&set).into_iter().filter(|f| f.ends_with(".service")).collect();
    assert_eq!(units, ["machine-01/chat-a-together-0.service", "machine-02/chat-a-together-1.service", "machine-03/chat-a-together-2.service"]);
    let endpoints = text_of(&set, "chat-a-endpoints.yaml");
    for address in ["10.0.0.11", "10.0.0.12", "10.0.0.13"] {
        assert_eq!(endpoints.matches(&format!("\"address\": \"{address}\"")).count(), 1, "{endpoints}");
    }

    // More than the site holds: refused, naming the process.
    let (mut rd, lock) = compile(&c, "chat-a");
    rd.pools[0].unit.devices_per_pod = 8;
    count(&mut rd, 9);
    let set = run(&rd, &lock, record_of(&c));
    let r = set.targets[0].refusals.iter().find(|r| r.rule == NO_MACHINE).unwrap_or_else(|| panic!("{:#?}", refusals(&set)));
    assert!(r.fact.contains("replica 8 of pool 'together'") && r.fact.contains("'gpu-80g'"), "{}", r.message());
}

/// Give the pool of chat-a a unit of two members of whole machines: a
/// reader on one and a writer on two, so each rank lands on its own machine.
fn two_members(rd: &mut ResolvedDeployment) {
    let d = rd.deployment.clone();
    let pool = &mut rd.pools[0];
    let member = |name: &str, runs: &str, pods: u64| MemberNode {
        id: ids::member(&d, &pool.name, name),
        name: name.to_string(),
        runs: vec![runs.to_string()],
        pods,
        devices_per_pod: 8,
        parallel: [("tp".to_string(), 8)].into_iter().collect(),
        cadence: Some("request".to_string()),
    };
    pool.unit.members = vec![member("reader", "read-prompt", 1), member("writer", "write-answer", 2)];
}

#[test]
fn a_unit_of_members_binds_its_ranks_into_one_failure_domain() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    two_members(&mut rd);
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    let names = ["chat-a-together-reader-rank0", "chat-a-together-writer-rank0", "chat-a-together-writer-rank1"];
    let machines = ["machine-01", "machine-02", "machine-03"];
    for (i, n) in names.iter().enumerate() {
        let unit = text_of(&set, &format!("{}/{n}.service", machines[i]));
        let binds: Vec<&str> = unit.lines().filter_map(|l| l.strip_prefix("BindsTo=")).collect();
        let others: Vec<String> = names.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| format!("{o}.service")).collect();
        assert_eq!(binds, others, "{n} binds to every other rank of its unit:\n{unit}");
    }
    let worker = text_of(&set, "machine-03/chat-a-together-writer-rank1.service");
    assert!(worker.lines().any(|l| l == "After=chat-a-together-writer-rank0.service"), "the engine starts its leader first:\n{worker}");
    assert!(worker.contains("--node-rank ${PACT_NODE_RANK}") && worker.contains("--leader ${PACT_LEADER_ADDRESS}"), "{worker}");
    // The writer's leader is its own first machine, machine-02.
    let env = text_of(&set, "machine-03/chat-a-together-writer-rank1.env");
    for line in ["PACT_NODE_RANK=1", "PACT_LEADER_ADDRESS=10.0.0.12"] {
        assert!(env.lines().any(|l| l == line), "{line} in\n{env}");
    }
    assert!(!text_of(&set, "machine-02/chat-a-together-writer-rank0.service").contains("After="), "the leader waits for no one");
}

/// The affinity lines a site whose classes say their cores adds to the
/// record. The worked catalogue's classes say none, so its record lists
/// none of them (every slot it lists is written by some worked deployment).
fn with_affinity(mut record: TargetRecord) -> TargetRecord {
    let alt = |path: &str, why: &str| {
        vec![SlotAlt {
            path: path.to_string(),
            within: None,
            versions: None,
            read_from: format!("unverified: systemd.exec manual, {why}; no clone holds it"),
        }]
    };
    record.slots.insert("cpu-affinity".into(), alt("CPUAffinity={}", "CPUAffinity="));
    record.slots.insert("numa-policy".into(), alt("NUMAPolicy=bind", "NUMAPolicy="));
    record.slots.insert("numa-mask".into(), alt("NUMAMask={}", "NUMAMask="));
    record
}

const CPU_CLUSTER: &str = "description: One box of two processor sockets and no accelerator.
region: region-3
devices:
  cpu-64c:
    kind: cpu
    per-node: 2
    scale-up: 1
    memory: 128 GB
    host-memory: 256 GB
    cores: 64
    sockets: 2
    numa-nodes: 2
    platform: {name: device-runtime, version: \"12.4\"}
sharing: [exclusive]
levels:
  node: {contains: []}
over: [tcp]
profile: site
";

const CPU_PROBED: &str = "probed-at: \"2026-12-01T00:00:00Z\"
machines:
  box-1: {address: \"10.0.2.11\", class: cpu-64c, devices: 2}
";

#[test]
fn a_cpu_only_cluster_renders_with_each_instance_held_to_its_cores() {
    let chat = std::fs::read_to_string(repo().join("examples/serving/deployments/chat-a/deployment.yaml")).unwrap();
    let chat = chat
        .replace("cluster: site-a", "cluster: edge-box")
        .replace("class: gpu-80g", "class: cpu-64c")
        .replace("together: {at-least: 1,", "together: {at-least: 2,");
    let one = chat.replace("together: {at-least: 2,", "together: {at-least: 1,");
    let c = overlay(
        "bare-metal-cpu",
        &[
            ("clusters/edge-box/cluster.yaml", CPU_CLUSTER),
            ("clusters/edge-box/probed.yaml", CPU_PROBED),
            ("deployments/chat-cpu/deployment.yaml", &chat),
            ("deployments/chat-one/deployment.yaml", &one),
        ],
        &[],
    );
    let (rd, lock) = compile(&c, "chat-one");
    assert_eq!(rd.cluster.classes[0].kind.as_deref(), Some("cpu"));
    let set = run(&rd, &lock, with_affinity(record_of(&c)));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    // One socket's worth of the box: the first of its two devices.
    let unit = text_of(&set, "box-1/chat-one-together.service");
    assert!(unit.lines().any(|l| l == "CPUAffinity=0-31"), "{unit}");
    assert!(unit.lines().any(|l| l == "NUMAPolicy=bind") && unit.lines().any(|l| l == "NUMAMask=0"), "{unit}");
    assert!(text_of(&set, "chat-one-endpoints.yaml").contains("\"address\": \"10.0.2.11\""));

    // Without the record's directive, no affinity is written.
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    assert!(!text_of(&set, "box-1/chat-one-together.service").contains("CPUAffinity"));

    // A second replica has the box's devices, and not its ports: the first
    // listens on them. Refused, naming them.
    let (rd, lock) = compile(&c, "chat-cpu");
    let set = run(&rd, &lock, with_affinity(record_of(&c)));
    let r = set.targets[0].refusals.iter().find(|r| r.rule == NO_MACHINE).unwrap_or_else(|| panic!("{:#?}", refusals(&set)));
    assert!(r.fact.contains("replica 1") && r.fact.contains("8000"), "{}", r.message());
}

const EDGE: &str = "description: One box, its own gateway with the walker, and the engine agent beside each engine; no controller.
runs: [engine-agent, gateway, walker]
";

#[test]
fn the_edge_profile_leaves_the_count_unrendered_and_refuses_only_a_tuned_never_field() {
    let c = overlay_said(
        "bare-metal-edge",
        &[("records/profiles/edge.yaml", EDGE)],
        &[("clusters/site-a/cluster.yaml", "profile: site", "profile: edge")],
    );
    // Checking already refuses every tuned decision at a site that runs no
    // controller (docs/102 §15 test 34, `serving/a-feature-this-profile-lacks`),
    // and nothing else; the render below holds the same line where a
    // tuned field is `never`, for a catalogue rendered anyway.
    let errors: Vec<(&str, String)> = c.diags.items().iter().filter(|d| d.severity == pact_diag::Severity::Error).map(|d| (d.rule, d.message.clone())).collect();
    assert!(errors.iter().all(|(rule, m)| *rule == "serving/a-feature-this-profile-lacks" && m.contains(" tunes '")), "{errors:#?}");
    assert!(errors.iter().any(|(_, m)| m.contains("Deployment 'moe-pd' tunes 'pools.writers.settings.spec.drafts-per-round'")), "{errors:#?}");
    let (rd, lock) = compile(&c, "chat-a");
    assert_eq!(profile_of(&rd), [Piece::EngineAgent, Piece::Gateway, Piece::Walker]);
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    let t = &set.targets[0];
    for path in ["replicas.pools.together.follows", "replicas.pools.together.at-most"] {
        assert!(t.unrendered.iter().any(|u| u.path == path), "{path}: {:?}", t.unrendered);
    }
    assert!(!t.carried.iter().any(|x| x.by == Piece::Controller), "{:?}", t.carried);

    // moe-pd tunes a setting (never, below `pools.*.settings`) and the
    // ratio of its pools (best-effort): the first is refused, the second
    // left unrendered.
    let (rd, lock) = compile(&c, "moe-pd");
    let set = run(&rd, &lock, record_of(&c));
    let t = &set.targets[0];
    let tuned: Vec<&str> = t.refusals.iter().filter(|r| r.rule == THIN_PIECE).filter_map(|r| r.path.as_deref()).collect();
    assert!(tuned.contains(&"pools.writers.settings.spec.drafts-per-round"), "{:#?}", refusals(&set));
    assert!(t.unrendered.iter().any(|u| u.path == "replicas.ratio" && u.why.contains("tuned")), "{:?}", t.unrendered);

    // At the site profile, which runs a controller, neither is a tuned
    // refusal.
    let ex = example();
    let (rd, lock) = compile(&ex, "moe-pd");
    let set = run(&rd, &lock, record_of(&ex));
    assert!(
        !set.targets[0].refusals.iter().any(|r| r.rule == THIN_PIECE && r.fact.contains("tuned")),
        "{:#?}",
        refusals(&set)
    );
}

#[test]
fn observe_reads_every_unit_back_at_the_locked_revision() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    count(&mut rd, 2);
    let set = run(&rd, &lock, record_of(&c));
    let o = bare_metal().observe(&set.targets[0].objects, &record_of(&c));
    assert_eq!(o.units.len(), 1, "{o:#?}");
    assert_eq!(o.units[0].unit, "chat-a#pool/together/unit");
    assert_eq!(o.units[0].revision.as_deref(), Some(lock.short().as_str()));
    assert_eq!(o.units[0].replicas, Some(2));
    assert!(o.co_writers.is_empty());
}

#[test]
fn a_render_is_byte_identical_every_time() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-a");
    let first = serde_json::to_string(&run(&rd, &lock, record_of(&c)).to_json()).unwrap();
    for _ in 0..3 {
        let (rd, lock) = compile(&example(), "chat-a");
        assert_eq!(first, serde_json::to_string(&run(&rd, &lock, record_of(&c)).to_json()).unwrap());
    }
}

/// `examples/serving` copied with site B's probe taken away: a site whose
/// machines no probe has read.
fn site_b_unprobed() -> pact_loader::serving::Checked {
    let dir = fresh("bare-metal-site-b-unprobed");
    copy_tree(&repo().join("examples/serving"), &dir);
    std::fs::remove_file(dir.join("clusters/site-b/probed.yaml")).unwrap();
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// Mutation, measured: passing the environment file to the container runner
/// (`--env-file=`), which keeps the quotes, fails this.
#[test]
fn the_container_is_given_each_variable_by_name() {
    let (mut rd, lock) = compile(&example(), "chat-a");
    rd.pools[0].engine.env.insert("ENGINE_EXTRA".to_string(), "--log level=\"info\"".to_string());
    let set = run(&rd, &lock, record_of(&example()));
    assert!(refusals(&set).is_empty(), "{:?}", refusals(&set));
    let env = text_of(&set, "machine-01/chat-a-together.env");
    assert!(env.contains("ENGINE_EXTRA=\"--log level=\\\"info\\\"\"\n"), "{env}");
    let unit = text_of(&set, "machine-01/chat-a-together.service");
    assert!(!unit.contains("--env-file"), "{unit}");
    for name in ["ENGINE_EXTRA", "ENGINE_METRICS_PORT", "ACCELERATOR_VISIBLE_DEVICES"] {
        assert!(unit.contains(&format!(" --env={name} ")), "{name} in {unit}");
    }
}

/// Mutation, measured: writing every value of the document as text fails
/// this.
#[test]
fn a_json_document_of_settings_holds_numbers_and_booleans() {
    let c = example();
    let (mut rd, _) = compile(&c, "chat-a");
    let mut size = rd.pools[0].engine.settings[0].clone();
    size.into = Some("json-path-in".to_string());
    size.inside = Some("--cache-config".to_string());
    size.path = Some("block.size".to_string());
    size.spelled = Some("16".to_string());
    let mut offload = size.clone();
    offload.path = Some("offload".to_string());
    offload.spelled = Some("false".to_string());
    let mut layout = size.clone();
    layout.path = Some("block.layout".to_string());
    layout.spelled = Some("paged".to_string());
    rd.pools[0].engine.settings = vec![size, offload, layout];
    let a = pact_render::launch::assemble(&rd, &rd.pools[0], &record_of(&c), None);
    let at = a.leader.iter().position(|x| x == "--cache-config").expect("the flag");
    assert_eq!(a.leader[at + 1], r#"{"block":{"layout":"paged","size":16},"offload":false}"#);
}
