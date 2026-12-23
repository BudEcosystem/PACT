//! **Supervision on bare metal** (docs/102 §6.7, §6.9 "the plane is not thin
//! here", §14 row 3b): every service unit is restarted on failure at most its
//! pool's `restarts` budget within its window (or, when the pool writes
//! none, the service manager's own defaults as the record writes them out),
//! watched through the engine's `alive` probe where the record spells a
//! watchdog; the ranks of a unit stay one failure domain; the fence
//! generation is in every header when set and read back with a drain; and
//! the first data-parallel rank of a machine is worked out here, never on the
//! machine.
//!
//! Mutations, measured (each made in `targets/bare_metal.rs`, seen to fail
//! the test named, and undone):
//! - the pool's budget ignored for the record's default:
//!   `a_unit_restarts_on_failure_within_its_pools_budget`;
//! - a zero budget still restarting: `a_unit_restarts_on_failure_within_its_pools_budget`;
//! - a window outside the shared time-span units written as it stands:
//!   `a_window_the_service_manager_would_read_otherwise_is_left_unrendered`;
//! - the watchdog asked on the probe's port name instead of its number, and
//!   a watchdog written for an engine with no `alive` probe:
//!   `the_watchdog_asks_the_engines_alive_probe`;
//! - `dp-start-rank` given the machine rank alone:
//!   `the_first_data_parallel_rank_of_a_machine_is_a_literal_of_its_environment`;
//! - the generation left out of `header`, and `pact/drained` ignored by
//!   `observe_text`: `the_generation_is_written_and_read_back_with_a_drain`;
//! - the endpoints port written as a number (shared with the batch
//!   scheduler): measured on `slurm_generation_endpoints_and_rotation`.

mod support;

use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::{Body, Mode, RenderSet, Renderer, Request, TargetRecord};
use support::*;

fn bare_metal() -> &'static dyn Renderer {
    pact_render::renderer("bare-metal").expect("the bare-metal renderer is built in")
}

fn record_of(c: &pact_loader::serving::Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "bare-metal").unwrap()
}

fn run(rd: &ResolvedDeployment, lock: &Lock, record: TargetRecord) -> RenderSet {
    let req = Request {
        target: "bare-metal".to_string(),
        renderer: bare_metal(),
        record,
        substrate: None,
        mode: Some(Mode::Native),
    };
    render(rd, lock, &[req], &every_piece())
}

fn text_of(set: &RenderSet, file: &str) -> String {
    let o = set.targets[0].objects.iter().find(|o| o.file == file).unwrap_or_else(|| panic!("no {file}"));
    match &o.body {
        Body::Text { text, .. } => text.clone(),
        Body::Manifest(v) => pact_render::yaml::emit(v),
    }
}

/// The worked catalogue with chat-a's pool given `restarts`.
fn with_restarts(budget: &str) -> pact_loader::serving::Checked {
    let dir = fresh("bare-metal-restarts");
    copy_tree(&repo().join("examples/serving"), &dir);
    let p = dir.join("deployments/chat-a/deployment.yaml");
    let text = std::fs::read_to_string(&p).unwrap();
    let from = "    speaks: {tool-calls: json-calls, reasoning: think-tags}\n";
    assert!(text.contains(from));
    std::fs::write(&p, text.replace(from, &format!("{from}    restarts: {budget}\n"))).unwrap();
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

const UNIT: &str = "machine-01/chat-a-together.service";

fn lines(text: &str, prefix: &str) -> Vec<String> {
    text.lines().filter(|l| l.starts_with(prefix)).map(str::to_string).collect()
}

#[test]
fn a_unit_restarts_on_failure_within_its_pools_budget() {
    let c = with_restarts("{at-most: 3, within: 10m}");
    let (rd, lock) = compile(&c, "chat-a");
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", set.targets[0].refusals);
    let unit = text_of(&set, UNIT);
    assert_eq!(lines(&unit, "StartLimit"), ["StartLimitBurst=3", "StartLimitIntervalSec=10m"]);
    assert_eq!(lines(&unit, "Restart="), ["Restart=on-failure"]);
    let at = |l: &str| unit.lines().position(|x| x == l).unwrap();
    assert!(at("[Unit]") < at("StartLimitBurst=3") && at("StartLimitBurst=3") < at("[Service]") && at("[Service]") < at("Restart=on-failure"), "{unit}");
    let t = &set.targets[0];
    for path in ["pools.together.restarts.at-most", "pools.together.restarts.within"] {
        assert!(t.reads.iter().any(|r| r == path), "{path} read: {:?}", t.reads);
    }

    // No budget written: the service manager's defaults, as the record writes them.
    let c = example();
    let (rd, lock) = compile(&c, "chat-a");
    let unit = text_of(&run(&rd, &lock, record_of(&c)), UNIT);
    assert_eq!(lines(&unit, "StartLimit"), ["StartLimitBurst=5", "StartLimitIntervalSec=10s"]);

    // A budget of none: never restarted in place, replaced instead.
    let c = with_restarts("{at-most: 0, within: 10m}");
    let (rd, lock) = compile(&c, "chat-a");
    let unit = text_of(&run(&rd, &lock, record_of(&c)), UNIT);
    assert!(lines(&unit, "StartLimit").is_empty() && lines(&unit, "Restart=").is_empty(), "{unit}");
}

#[test]
fn a_window_the_service_manager_would_read_otherwise_is_left_unrendered() {
    let c = with_restarts("{at-most: 3, within: 2 minutes}");
    let (rd, lock) = compile(&c, "chat-a");
    let set = run(&rd, &lock, record_of(&c));
    let unit = text_of(&set, UNIT);
    assert!(lines(&unit, "StartLimit").is_empty() && lines(&unit, "Restart=").is_empty(), "{unit}");
    let left = set.targets[0].unrendered.iter().find(|u| u.path == "pools.together.restarts.within").expect("left unrendered");
    assert!(left.why.contains("2 minutes"), "{}", left.why);
}

#[test]
fn the_watchdog_asks_the_engines_alive_probe() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    let unit = text_of(&run(&rd, &lock, record_of(&c)), UNIT);
    let exec = lines(&unit, "ExecStart=").remove(0);
    let watch = "\"--health-cmd=curl -fsS http://127.0.0.1:8000/alive\" --health-interval=30s --health-on-failure=kill --entrypoint=/usr/bin/token-engine-a registry.example/token-engine-a:1.4 ";
    assert!(exec.contains(watch), "the watchdog before the image:\n{exec}");

    rd.pools[0].engine.probes.retain(|p| p.name != "alive");
    let unit = text_of(&run(&rd, &lock, record_of(&c)), UNIT);
    assert!(!unit.contains("--health-cmd"), "no alive probe, no watchdog:\n{unit}");
}

#[test]
fn the_first_data_parallel_rank_of_a_machine_is_a_literal_of_its_environment() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-pp2");
    let pool = &mut rd.pools[0];
    pool.unit.parallel.insert("dp".to_string(), 4);
    pool.engine.launch.as_mut().unwrap().workers.extend(["--dp-start".to_string(), "var:dp-start-rank".to_string()]);
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.targets[0].refusals.iter().any(|r| r.rule == pact_render::launch::NOT_SUPPLIED), "{:#?}", set.targets[0].refusals);
    let worker = text_of(&set, "node-b2/chat-pp2-stages-rank1.env");
    assert!(worker.lines().any(|l| l == "PACT_DP_START_RANK=2"), "rank 1 of 2 machines, two data-parallel ranks each:\n{worker}");
    let unit = text_of(&set, "node-b2/chat-pp2-stages-rank1.service");
    assert!(unit.contains("--dp-start ${PACT_DP_START_RANK}"), "{unit}");
    assert!(!unit.contains("$(("), "{unit}");
}

#[test]
fn the_generation_is_written_and_read_back_with_a_drain() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-a");
    rd.revision.generation = Some(9);
    let set = run(&rd, &lock, record_of(&c));
    let unit = text_of(&set, UNIT);
    assert!(unit.lines().any(|l| l == "# pact/generation: 9"), "{unit}");
    let mut objects = set.targets[0].objects.clone();
    let o = bare_metal().observe(&objects, &record_of(&c));
    assert_eq!((o.units[0].generation, o.units[0].drained), (Some(9), false));
    for o in objects.iter_mut().filter(|o| o.file == UNIT) {
        if let Body::Text { text, .. } = &mut o.body {
            *text = format!("# pact/drained: yes\n{text}");
        }
    }
    let o = bare_metal().observe(&objects, &record_of(&c));
    assert_eq!((o.units.len(), o.units[0].drained), (1, true));
}

#[test]
fn every_rank_of_a_unit_is_held_to_one_budget_and_one_failure_domain() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    for (file, other) in [("node-b1/chat-pp2-stages-rank0.service", "chat-pp2-stages-rank1.service"), ("node-b2/chat-pp2-stages-rank1.service", "chat-pp2-stages-rank0.service")] {
        let unit = text_of(&set, file);
        assert!(unit.lines().any(|l| l == format!("BindsTo={other}")), "{file}:\n{unit}");
        assert_eq!(lines(&unit, "Restart="), ["Restart=on-failure"], "{file}");
    }
}
