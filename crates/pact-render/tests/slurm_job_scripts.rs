//! **The batch-scheduler renderer** (docs/102 §6.7, §9.3; plan §8.6): one
//! batch script per unit, one launch line per machine rank, directives from
//! the record's slots, the launch variables from what the scheduler gives a
//! process, a heterogeneous job only for a unit of members, and an endpoints
//! file with the probed addresses.
//!
//! The pp-2 example runs on site B, which the worked catalogue gives neither
//! probed machines nor a profile; these tests copy the catalogue and add both
//! (`site_b_probed`), as integration is asked to (requests-to-integration
//! R-S5-2, R-S7-2), with the leader's port the engine's own (R-S5-1).
//!
//! Mutations, measured (each made in `targets/slurm.rs` or
//! `targets/bare_metal.rs`, seen to fail the test named, and undone; the
//! runner is NOTES/work-s7/mutate.py):
//! - `nodes` written from the devices per machine instead of the pods, and
//!   the rank lines written for rank 0 only:
//!   `the_pp2_example_is_one_job_of_two_machines_with_one_launch_line_per_rank`;
//! - the machines sorted by name in reverse before placing:
//!   `the_job_is_pinned_to_the_machines_placed_first_fit_by_name`;
//! - the check for an empty `machines:` disabled:
//!   `with_no_probed_machines_the_endpoints_file_is_refused_naming_probed_yaml`;
//! - the refusals of `launch::assemble` dropped:
//!   `a_variable_the_engine_needs_and_the_record_does_not_supply_is_refused_by_name`;
//! - a unit of members written as one job (`several` always false):
//!   `a_unit_of_members_is_one_heterogeneous_job`;
//! - `observe_text` finding no unit label: `observe_reads_every_unit_back_at_the_locked_revision`;
//! - every `replicas.pools.<p>.*` read instead of `at-least` alone:
//!   `the_count_is_at_least_and_the_rest_is_the_controllers`;
//! - a per-render counter written into the revision label (as a clock
//!   would be): `a_render_is_byte_identical_from_any_copy_of_the_tree`.

mod support;

use std::path::Path;

use pact_loader::serving::resolved::{MemberNode, ResolvedDeployment, ids};
use pact_loader::serving::{Checked, lock::Lock};
use pact_render::{Body, Mode, Piece, RenderSet, Renderer, Request, TargetRecord};
use support::*;

/// A copy of the worked catalogue whose site B has probed machines of four
/// devices, three of them. Two changes integration is asked for are laid over it
/// where the tree does not have them yet, so this render does not move when
/// they land: site B runs the site profile (R-S5-2), and the leader's port is
/// the engine's own `coordination` port (R-S5-1).
fn site_b_probed() -> Checked {
    let dir = fresh("slurm-site-b");
    copy_tree(&repo().join("examples/serving"), &dir);
    let cluster = dir.join("clusters/site-b/cluster.yaml");
    let mut text = std::fs::read_to_string(&cluster).unwrap();
    if !text.lines().any(|l| l.starts_with("profile:")) {
        text.push_str("profile: site\n");
        std::fs::write(&cluster, text).unwrap();
    }
    for engine in ["token-engine-a", "token-engine-b"] {
        let path = dir.join(format!("engines/{engine}.yaml"));
        let text = std::fs::read_to_string(&path).unwrap();
        if !text.contains("port:coordination") {
            let text = text
                .replace("\"var:leader-port\"", "\"port:coordination\"")
                .replace("\nports:\n", "\nports:\n  coordination: {number: 29500, serves: [control]}\n");
            std::fs::write(&path, text).unwrap();
        }
    }
    std::fs::write(
        dir.join("clusters/site-b/probed.yaml"),
        "probed-at: \"2026-12-01T00:00:00Z\"\nmachines:\n  node-b1: {address: \"10.0.1.11\", class: gpu-48g, devices: 4}\n  node-b2: {address: \"10.0.1.12\", class: gpu-48g, devices: 4}\n  node-b3: {address: \"10.0.1.13\", class: gpu-48g, devices: 4}\n",
    )
    .unwrap();
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn slurm() -> &'static dyn Renderer {
    pact_render::renderer("slurm").expect("the slurm renderer is built in")
}

fn record_of(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "slurm").expect("records/render-targets/slurm.yaml")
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
        target: "slurm".to_string(),
        renderer: slurm(),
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

/// Every object, its file and body, the revision written as `<revision>`
/// (the lock digest moves with every record and renderer in the catalogue).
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

fn refusals(set: &RenderSet) -> Vec<String> {
    set.targets.iter().flat_map(|t| t.refusals.iter().map(|r| format!("{}: {}", r.rule, r.message()))).collect()
}

#[test]
fn the_pp2_example_is_one_job_of_two_machines_with_one_launch_line_per_rank() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));

    let batch = text_of(&set, "chat-pp2-stages.sbatch");
    for line in ["#SBATCH --nodes=2", "#SBATCH --ntasks-per-node=1", "#SBATCH --gpus-per-node=4", "#SBATCH --switches=1", "#SBATCH --time=7-00:00:00"] {
        assert!(batch.lines().any(|l| l == line), "{line} in\n{batch}");
    }
    assert!(!batch.contains("hetjob"), "a unit of one member is no heterogeneous job:\n{batch}");
    assert!(batch.lines().any(|l| l == "srun --kill-on-bad-exit=1 bash chat-pp2-stages.ranks.sh"), "{batch}");

    let ranks = text_of(&set, "chat-pp2-stages.ranks.sh");
    let launch: Vec<&str> = ranks.lines().filter(|l| l.contains(") exec ")).collect();
    assert_eq!(launch.len(), 2, "one launch line per machine rank:\n{ranks}");
    assert!(launch[0].starts_with("0) exec ") && launch[0].contains("--devices 4"), "{ranks}");
    assert!(launch[1].starts_with("1) exec ") && launch[1].contains("--nodes 2"), "statics are literals: {ranks}");
    assert!(launch[1].contains("--node-rank \"$SLURM_PROCID\""), "dynamic ones the scheduler's own: {ranks}");
    assert!(ranks.lines().any(|l| l == "case \"$SLURM_PROCID\" in"), "{ranks}");

    for (file, body) in texts(&set) {
        assert!(!body.contains("$(("), "{file} computes with $((:\n{body}");
    }
    golden("slurm/chat-pp2.txt", &shown(&set, &lock));
}

#[test]
fn the_job_is_pinned_to_the_machines_placed_first_fit_by_name() {
    let c = site_b_probed();
    let (mut rd, lock) = compile(&c, "chat-pp2");
    // Listed out of order, and the first by name too small: placement is by
    // name and holds each machine's devices.
    rd.cluster.machines.reverse();
    if let Some(m) = rd.cluster.machines.iter_mut().find(|m| m.name == "node-b1") {
        m.devices = Some(2);
    }
    let set = run(&rd, &lock, record_of(&c));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    let batch = text_of(&set, "chat-pp2-stages.sbatch");
    assert!(batch.lines().any(|l| l == "#SBATCH --nodelist=node-b2,node-b3"), "{batch}");
    let endpoints = text_of(&set, "chat-pp2-endpoints.yaml");
    assert!(endpoints.contains("\"address\": \"10.0.1.12\""), "the leader's probed address: {endpoints}");
}

#[test]
fn with_no_probed_machines_the_endpoints_file_is_refused_naming_probed_yaml() {
    let c = site_b_unprobed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    let t = &set.targets[0];
    let r = t
        .refusals
        .iter()
        .find(|r| r.rule == pact_render::targets::bare_metal::NO_MACHINE)
        .unwrap_or_else(|| panic!("{:#?}", refusals(&set)));
    assert!(r.fact.contains("clusters/site-b/probed.yaml") && r.fact.contains("endpoints file"), "{}", r.message());
    assert!(!t.objects.iter().any(|o| o.kind == "endpoints-file"), "no endpoints file without addresses");
}

#[test]
fn a_variable_the_engine_needs_and_the_record_does_not_supply_is_refused_by_name() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let mut record = record_of(&c);
    assert!(record.supplies.remove("leader-address").is_some());
    let set = run(&rd, &lock, record);
    let r = set.targets[0]
        .refusals
        .iter()
        .find(|r| r.rule == pact_render::launch::NOT_SUPPLIED)
        .unwrap_or_else(|| panic!("{:#?}", refusals(&set)));
    assert!(r.fact.contains("'leader-address'") && r.fact.contains("records/render-targets/slurm.yaml"), "{}", r.message());

    // A variable of the kernel no scheduler gives: the first data-parallel
    // rank a machine holds.
    let (mut rd, lock) = compile(&c, "chat-pp2");
    rd.pools[0].engine.launch.as_mut().unwrap().workers.extend(["--dp-start".to_string(), "var:dp-start-rank".to_string()]);
    let set = run(&rd, &lock, record_of(&c));
    let r = set.targets[0]
        .refusals
        .iter()
        .find(|r| r.rule == pact_render::launch::NOT_SUPPLIED)
        .unwrap_or_else(|| panic!("{:#?}", refusals(&set)));
    assert!(r.fact.contains("'dp-start-rank'") && r.fact.contains("records/render-targets/slurm.yaml"), "{}", r.message());
}

/// The record lines a heterogeneous job needs. The worked catalogue has no
/// unit of members, so its record lists none of them (every slot it lists
/// is written by some worked deployment); a site that runs one adds these.
fn with_heterogeneous_jobs(mut record: TargetRecord) -> TargetRecord {
    let alt = |path: &str| {
        vec![pact_render::record::SlotAlt {
            path: path.to_string(),
            within: None,
            versions: None,
            read_from: "unverified: sbatch's manual, heterogeneous jobs; no clone holds it".to_string(),
        }]
    };
    record.slots.insert("het-separator".into(), alt("#SBATCH hetjob"));
    record.slots.insert("het-launch".into(), alt("srun --het-group=* --kill-on-bad-exit=1 bash {} &"));
    record.slots.insert("het-wait".into(), alt("wait"));
    record
}

/// Give the pool of chat-pp2 a unit of two members, one machine each, as
/// the resolved deployment holds a written `unit.members`.
fn two_members(rd: &mut ResolvedDeployment) {
    let d = rd.deployment.clone();
    let pool = &mut rd.pools[0];
    let member = |name: &str, runs: &str| MemberNode {
        id: ids::member(&d, &pool.name, name),
        name: name.to_string(),
        runs: vec![runs.to_string()],
        pods: 1,
        devices_per_pod: 4,
        parallel: [("tp".to_string(), 4)].into_iter().collect(),
        cadence: Some("request".to_string()),
    };
    pool.unit.members = vec![member("reader", "read-prompt"), member("writer", "write-answer")];
}

#[test]
fn a_unit_of_members_is_one_heterogeneous_job() {
    let c = site_b_probed();
    let (mut rd, lock) = compile(&c, "chat-pp2");
    two_members(&mut rd);
    let set = run(&rd, &lock, with_heterogeneous_jobs(record_of(&c)));
    assert!(!set.refused(), "{:#?}", refusals(&set));
    let batch = text_of(&set, "chat-pp2-stages.sbatch");
    assert_eq!(batch.lines().filter(|l| *l == "#SBATCH hetjob").count(), 1, "two components:\n{batch}");
    assert_eq!(batch.lines().filter(|l| *l == "#SBATCH --nodes=1").count(), 2, "{batch}");
    assert!(batch.lines().any(|l| l == "srun --het-group=0 --kill-on-bad-exit=1 bash chat-pp2-stages-reader.ranks.sh &"), "{batch}");
    assert!(batch.lines().any(|l| l == "srun --het-group=1 --kill-on-bad-exit=1 bash chat-pp2-stages-writer.ranks.sh &"), "{batch}");
    assert!(batch.lines().any(|l| l == "#SBATCH --nodelist=node-b1") && batch.lines().any(|l| l == "#SBATCH --nodelist=node-b2"), "{batch}");
    for m in ["reader", "writer"] {
        let ranks = text_of(&set, &format!("chat-pp2-stages-{m}.ranks.sh"));
        assert!(ranks.contains(&format!("# pact/member: {m}")), "{ranks}");
        assert_eq!(ranks.lines().filter(|l| l.contains(") exec ")).count(), 1, "{ranks}");
    }

    // The worked record spells no heterogeneous job: refused by the slot.
    let set = run(&rd, &lock, record_of(&c));
    assert!(
        set.targets[0].refusals.iter().any(|r| r.rule == pact_render::record::CANNOT_CARRY && r.fact.contains("'het-separator'")),
        "{:#?}",
        refusals(&set)
    );
}

#[test]
fn the_count_is_at_least_and_the_rest_is_the_controllers() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    let t = &set.targets[0];
    assert!(t.reads.iter().any(|r| r == "replicas.pools.stages.at-least"), "{:?}", t.reads);
    for path in ["replicas.pools.stages.at-most", "replicas.pools.stages.follows"] {
        assert!(t.carried.iter().any(|x| x.path == path && x.by == Piece::Controller), "{path}: {:?}", t.carried);
    }
    // At a site that runs no controller they are left unrendered: both are
    // best-effort.
    let req = Request {
        target: "slurm".to_string(),
        renderer: slurm(),
        record: record_of(&c),
        substrate: None,
        mode: Some(Mode::Native),
    };
    let set = render(&rd, &lock, &[req], &[Piece::Walker, Piece::Gateway, Piece::EngineAgent]);
    let t = &set.targets[0];
    assert!(!set.refused(), "{:#?}", refusals(&set));
    for path in ["replicas.pools.stages.at-most", "replicas.pools.stages.follows"] {
        assert!(t.unrendered.iter().any(|x| x.path == path), "{path}: {:?}", t.unrendered);
    }
}

#[test]
fn observe_reads_every_unit_back_at_the_locked_revision() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    let o = slurm().observe(&set.targets[0].objects, &record_of(&c));
    assert_eq!(o.units.len(), 1, "{o:#?}");
    assert_eq!(o.units[0].unit, "chat-pp2#pool/stages/unit");
    assert_eq!(o.units[0].revision.as_deref(), Some(lock.short().as_str()));
    assert_eq!(o.units[0].replicas, Some(1));
    assert!(o.co_writers.is_empty(), "the scheduler has no controller of its own that writes what pact writes");
}

#[test]
fn a_render_is_byte_identical_from_any_copy_of_the_tree() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let first = run(&rd, &lock, record_of(&c));
    let again = run(&rd, &lock, record_of(&c));
    assert_eq!(first.to_json(), again.to_json());

    let other = site_b_probed();
    assert_ne!(Path::new(other.root.as_str()), Path::new(c.root.as_str()));
    let (rd2, lock2) = compile(&other, "chat-pp2");
    let elsewhere = run(&rd2, &lock2, record_of(&other));
    assert_eq!(lock.digest, lock2.digest);
    assert_eq!(serde_json::to_string(&first.to_json()).unwrap(), serde_json::to_string(&elsewhere.to_json()).unwrap());
}

/// `examples/serving` copied with site B's probe taken away: a site whose
/// machines no probe has read.
fn site_b_unprobed() -> pact_loader::serving::Checked {
    let dir = fresh("slurm-site-b-unprobed");
    copy_tree(&repo().join("examples/serving"), &dir);
    std::fs::remove_file(dir.join("clusters/site-b/probed.yaml")).unwrap();
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}
