//! **Every launch variable is supplied or refused on the text targets**
//! (docs/102 §4.5, §6.7, §14 row 3b): for each variable of the closed kernel
//! (`spec/serving-fit.yaml` `launch-variables:`), a worker started with
//! `var:<it>` on the batch scheduler and on bare metal either gets it — a
//! static one as the literal the compiler computed, a dynamic one as the
//! target's record supplies it — or the render is refused naming it. Never
//! a launch line holding a `var:` reference, never one computing with `$((`.
//!
//! On the worked catalogue's two-machine unit (chat-pp2 on site B), so the
//! workers' launch is the one read.
//!
//! What each record leaves unsupplied is held to an exact list, so a record
//! that drops a variable — or a kernel that grows one — is seen here:
//! the scheduler gives no first data-parallel rank and the record computes
//! none (no arithmetic on the machine), so `dp-start-rank` is refused there;
//! bare metal writes every one.
//!
//! Mutations, measured: `local-rank` taken out of
//! `records/render-targets/slurm.yaml`'s `supplies:`, and `dp-start-rank`
//! taken out of `bare-metal.yaml`, each fail this file (the refused list
//! differs).

use std::collections::BTreeSet;
use std::path::Path;

use camino::{Utf8Path, Utf8PathBuf};
use pact_loader::serving::lock::compute;
use pact_loader::serving::resolve;
use pact_render::launch::{NOT_SUPPLIED, kernel};
use pact_render::{Body, Mode, Piece, Request, TargetRecord};

fn repo() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// For `target`, the kernel variables a worker's `var:` reference is refused
/// for, by name.
fn refused_on(target: &str) -> BTreeSet<String> {
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap(), &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let root: Utf8PathBuf = Utf8Path::from_path(&repo().join("examples/serving")).unwrap().to_path_buf();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    let cat = c.catalogue();
    let m = resolve::merged(&cat).into_iter().find(|m| !m.is_fixture && m.name == "chat-pp2").unwrap();
    let lock = compute(&cat, &c.authored, &m, &pact_render::compiler_id());
    let record = TargetRecord::from_catalogue(&cat, "render-targets", target).unwrap();
    let renderer = pact_render::renderer(record.renderer.as_deref().unwrap()).unwrap();

    let mut refused = BTreeSet::new();
    for var in kernel() {
        let mut rd = pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap();
        let flag = format!("--probe-{}", var.name);
        rd.pools[0].engine.launch.as_mut().unwrap().workers.extend([flag.clone(), format!("var:{}", var.name)]);
        let req = Request {
            target: target.to_string(),
            renderer,
            record: record.clone(),
            substrate: None,
            mode: Some(Mode::Native),
        };
        let set = pact_render::render(&rd, &lock, &[req], &Piece::ALL);
        let t = &set.targets[0];
        let named: Vec<_> = t.refusals.iter().filter(|r| r.rule == NOT_SUPPLIED && r.fact.contains(&format!("'{}'", var.name))).collect();
        if !named.is_empty() {
            refused.insert(var.name.clone());
            continue;
        }
        assert!(t.refusals.is_empty(), "{target}, {}: {:#?}", var.name, t.refusals);
        // Given: the worker's line holds the flag, and after it the literal
        // or the target's own reading of the variable, never the reference.
        let worker_line = t
            .objects
            .iter()
            .filter_map(|o| match &o.body {
                Body::Text { text, .. } => text.lines().find(|l| l.contains(&flag)).map(str::to_string),
                Body::Manifest(_) => None,
            })
            .next()
            .unwrap_or_else(|| panic!("{target}, {}: no line starts a worker with {flag}", var.name));
        let given = worker_line.split(&flag).nth(1).unwrap().split_whitespace().next().unwrap().trim_matches('"').to_string();
        assert!(!given.starts_with("var:") && !worker_line.contains("$(("), "{target}, {}: {worker_line}", var.name);
        match record.supplies.get(&var.name) {
            Some(s) => assert_eq!(given, s.reads_as, "{target}, {}: as the record supplies it", var.name),
            None => assert!(var.is_static && given.chars().all(|c| c.is_ascii_digit()), "{target}, {}: a literal, {given}", var.name),
        }
    }
    refused
}

#[test]
fn the_batch_scheduler_supplies_all_but_the_first_data_parallel_rank() {
    assert_eq!(refused_on("slurm"), BTreeSet::from(["dp-start-rank".to_string()]));
}

#[test]
fn bare_metal_supplies_every_launch_variable() {
    assert_eq!(refused_on("bare-metal"), BTreeSet::new());
}

#[test]
fn the_kernel_is_the_one_these_lists_were_written_against() {
    let names: Vec<String> = kernel().into_iter().map(|v| v.name).collect();
    assert_eq!(
        names,
        ["rank", "node-rank", "nodes", "devices-per-node", "local-rank", "world-size", "leader-address", "leader-port", "dp-start-rank", "dp-local", "dp-size", "own-address"],
        "a kernel that grows needs each text target's answer for the new variable"
    );
}
