//! **Launch variables are references, never arithmetic** (docs/102 §15 test
//! 31) — the render half; the checker half is S8's
//! `crates/pact-cli/tests/launch_variables_are_references_never_arithmetic.rs`.
//!
//! A text target writes a launch a shell or a service manager reads, where
//! `$(( … ))` would compute a rank on the machine and nothing would check it.
//! So a record line that holds `$((` is refused by the renderer, naming the
//! line, and no object it writes ever holds one — whether the `$((` came from
//! a slot, a supplied variable, a limit, or the engine's own launch.
//!
//! Mutations, measured (each made in `targets/bare_metal.rs`, seen to fail
//! the test named, and undone; the runner is NOTES/work-s7/mutate.py):
//! - `arithmetic_in_record` skipping the record's slots:
//!   `a_record_line_that_computes_is_refused_by_name`;
//! - it skipping `supplies:`: `a_supplied_variable_that_computes_is_refused_by_name`;
//! - `emit` writing the text whatever it holds:
//!   `a_launch_that_computes_is_never_written`.

mod support;

use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Checked, lock::Lock};
use pact_render::targets::bare_metal::ARITHMETIC;
use pact_render::{Body, Mode, Piece, RenderSet, Renderer, Request, TargetRecord};
use support::*;

const MARK: &str = "$((";

/// A copy of the worked catalogue whose site B has probed machines of four
/// devices, three of them. Two changes integration is asked for are laid over it
/// where the tree does not have them yet, so this render does not move when
/// they land: site B runs the site profile (R-S5-2), and the leader's port is
/// the engine's own `coordination` port (R-S5-1).
fn site_b_probed() -> Checked {
    let dir = fresh("arith-site-b");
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

fn record(c: &Checked, name: &str) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", name).unwrap()
}

fn run(rd: &ResolvedDeployment, lock: &Lock, name: &str, record: TargetRecord) -> RenderSet {
    let renderer: &dyn Renderer = pact_render::renderer(name).unwrap();
    let req = Request {
        target: name.to_string(),
        renderer,
        record,
        substrate: None,
        mode: Some(Mode::Native),
    };
    render(rd, lock, &[req], &Piece::ALL)
}

/// No object of the set holds `$((`.
fn never_computes(set: &RenderSet) {
    for o in set.targets.iter().flat_map(|t| t.objects.iter()) {
        let text = match &o.body {
            Body::Text { text, .. } => text.clone(),
            Body::Manifest(v) => v.to_string(),
        };
        assert!(!text.contains(MARK), "{} holds $((:\n{text}", o.file);
    }
}

fn arithmetic(set: &RenderSet) -> Vec<String> {
    set.targets[0].refusals.iter().filter(|r| r.rule == ARITHMETIC).map(|r| r.fact.clone()).collect()
}

#[test]
fn a_render_of_references_holds_no_arithmetic() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, "slurm", record(&c, "slurm"));
    assert!(!set.refused(), "{:?}", set.targets[0].refusals);
    assert!(!set.targets[0].objects.is_empty());
    never_computes(&set);
    let (rd, lock) = compile(&example(), "chat-a");
    let set = run(&rd, &lock, "bare-metal", record(&example(), "bare-metal"));
    assert!(!set.refused(), "{:?}", set.targets[0].refusals);
    never_computes(&set);
}

#[test]
fn a_record_line_that_computes_is_refused_by_name() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let mut rec = record(&c, "slurm");
    rec.slots.get_mut("define-leader-address").unwrap()[0].path = "export PACT_LEADER_ADDRESS=10.0.1.$((10 + 1))".to_string();
    let set = run(&rd, &lock, "slurm", rec);
    let found = arithmetic(&set);
    assert!(
        found.iter().any(|f| f.contains("slot 'define-leader-address'") && f.contains("records/render-targets/slurm.yaml")),
        "{found:?}"
    );
    never_computes(&set);

    // The same on bare metal, in a line of the unit file.
    let ex = example();
    let (rd, lock) = compile(&ex, "chat-a");
    let mut rec = record(&ex, "bare-metal");
    rec.slots.get_mut("exec-start").unwrap()[0].path = "ExecStart={} --shard $((1 + 1))".to_string();
    let set = run(&rd, &lock, "bare-metal", rec);
    assert!(arithmetic(&set).iter().any(|f| f.contains("slot 'exec-start'")), "{:?}", arithmetic(&set));
    never_computes(&set);
}

#[test]
fn a_supplied_variable_that_computes_is_refused_by_name() {
    let c = site_b_probed();
    let (rd, lock) = compile(&c, "chat-pp2");
    let mut rec = record(&c, "slurm");
    rec.supplies.get_mut("node-rank").unwrap().reads_as = "$(($SLURM_PROCID / 4))".to_string();
    let set = run(&rd, &lock, "slurm", rec);
    assert!(arithmetic(&set).iter().any(|f| f.contains("supplied variable 'node-rank'")), "{:?}", arithmetic(&set));
    never_computes(&set);
}

#[test]
fn a_launch_that_computes_is_never_written() {
    // The checker refuses `$((` in an engine record (S8); were one to reach
    // a render anyway, the object holding it is refused, not written.
    let c = site_b_probed();
    let (mut rd, lock) = compile(&c, "chat-pp2");
    rd.pools[0].engine.launch.as_mut().unwrap().workers.extend(["--shard".to_string(), "$((SLURM_PROCID * 4))".to_string()]);
    let set = run(&rd, &lock, "slurm", record(&c, "slurm"));
    assert!(arithmetic(&set).iter().any(|f| f.contains("rank-script")), "{:?}", arithmetic(&set));
    never_computes(&set);
}
