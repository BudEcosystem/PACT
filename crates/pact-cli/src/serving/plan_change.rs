//! `pact plan-change <DEPLOYMENT> --observed <FILE> --target <T> [--target <T2>…] [--bundle <FOLDER>…] [--json]`
//!
//! The plan of one live change (docs/102 §8): the deployment is compiled as
//! the target revision (a stale lock refuses, as `pact compile` does); the
//! observed state is read, with the stored compile output each running
//! revision names (`file:`, relative to the observed file); the target is
//! rendered on every `--target` at the generation above the observed one;
//! then the diff against what is observed, the gate it needs, and the plan
//! — its class, kind, `k`, the invariants it keeps and one DAG of ops across
//! every target.
//!
//! On a site whose profile says `egress: none`, what the site holds is read
//! from each `--bundle <folder>` (its `manifest.json`, every artefact
//! verified by its digest); a build of a pool needing an artefact the
//! target's lock pins and no bundle holds is refused
//! (`serving/an-artefact-the-site-does-not-hold`, `change::airgap`). With no
//! `--bundle` the site is taken to hold nothing: what is not known never
//! passes. On a site with a way out `--bundle` is not read.
//!
//! `capacity-at-least` is sized by the observed `sessions` metric and the
//! deployment's measurement's `per-class` (`measurements/<d>.yaml`) when
//! both are known (`change::capacity`); else by the floors, and the plan
//! says `capacity-from-floors`.
//!
//! Input and output only: what it decides is `pact_control`'s, reached through
//! the foundation's signatures (`change::diff`, `gate::decide`, `gate::key`,
//! `agent::realise`) and the planner (`change::plan`, `change::restore` for a
//! revision that `restores:` another). Nothing is applied.
//!
//! Exit 0 when the plan is ready or held (at its gate, behind a change in
//! flight), 1 when it is refused or an input does not read (diagnostics on
//! stderr), 2 when the command was misused. With `--json`, one JSON document
//! on stdout: `{deployment, target, generation, observed, diff, plan}`.
//!
//! Owner: slice S7.

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use pact_control::agent;
use pact_control::bundle::Manifest;
use pact_control::bundle::check::{MANIFEST_FILE, read_manifest};
use pact_control::change::plan::{Options, generation_of, plan_with, settings};
use pact_control::change::restore::{self, RestoreInput};
use pact_control::change::{self, Diff, Plan, PlanInput, Status};
use pact_control::gate::{self, GateInput};
use pact_control::observed::{self, Observed};
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_render::{Piece, Request, TargetRecord};
use serde_json::json;

use super::{Invocation, compile_one, deployment_folder, load};

fn on_the_command_line(rule: &'static str, message: String, fix: String) -> Diagnostic {
    Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix)
}

fn misused(d: Diagnostic) -> i32 {
    let mut said = Diagnostics::new();
    said.push(d);
    eprint!("{}", said.render());
    2
}

/// Run `pact plan-change`.
pub fn run(inv: &Invocation) -> Result<i32> {
    let Some(place) = deployment_folder(inv.path) else {
        return Ok(misused(on_the_command_line(
            "cli/plan-change-needs-a-deployment",
            format!("'{}' is not a deployment's folder in a catalogue; `pact plan-change` plans one deployment.", inv.path),
            "Name one deployment's folder: `pact plan-change <catalogue>/deployments/<name> --observed <file> --target <t>`.".to_string(),
        )));
    };
    let name = place.deployment.clone().unwrap_or_default();
    let Some(observed_file) = inv.value_of("--observed").map(Utf8PathBuf::from) else {
        return Ok(misused(on_the_command_line(
            "cli/plan-change-needs-an-observed-state",
            "`pact plan-change` was given no `--observed`: a change is planned from what is observed running.".to_string(),
            "Add `--observed <file>`: the observed state, as `pact observe` prints it.".to_string(),
        )));
    };
    let targets = inv.values_of("--target");
    if targets.is_empty() {
        return Ok(misused(on_the_command_line(
            "cli/no-such-target",
            "`pact plan-change` was given no `--target`.".to_string(),
            "Add `--target <name>` for each render-target record the deployment runs on.".to_string(),
        )));
    }
    let Ok(text) = std::fs::read_to_string(&observed_file) else {
        return Ok(misused(on_the_command_line(
            "cli/no-such-file",
            format!("'{observed_file}' cannot be read."),
            "Name the observed state's file.".to_string(),
        )));
    };

    let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
    let cat = checked.catalogue();
    let mut said = Diagnostics::new();
    let mut requests: Vec<Request> = Vec::new();
    for t in &targets {
        let Some(record) = TargetRecord::from_catalogue(&cat, "render-targets", t) else {
            let mut have: Vec<String> = cat.subject("render-targets").map(|m| m.keys().cloned().collect()).unwrap_or_default();
            have.sort();
            said.push(on_the_command_line(
                "cli/no-such-target",
                format!("The catalogue at '{}' has no render target called '{t}'.", place.root),
                format!("Name one of its render targets: {}.", have.join(", ")),
            ));
            continue;
        };
        let wanted = record.renderer.clone().unwrap_or_default();
        let Some(renderer) = pact_render::renderer(&wanted) else {
            said.push(on_the_command_line(
                "cli/no-renderer-for-target",
                format!("records/render-targets/{t}.yaml asks for the renderer '{wanted}', which is not built into this `pact`."),
                "Write `renderer:` as one this `pact` has built in.".to_string(),
            ));
            continue;
        };
        let substrate = record.substrate.as_deref().and_then(|s| TargetRecord::from_catalogue(&cat, "substrates", s));
        requests.push(Request {
            target: t.clone(),
            renderer,
            record,
            substrate,
            mode: None,
        });
    }
    if said.has_errors() {
        eprint!("{}", said.render());
        return Ok(2);
    }

    let compiled = match compile_one(&checked, &name) {
        Ok(c) => c,
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) refuse planning a change of {}.", ds.error_count(), inv.path);
            return Ok(1);
        }
    };
    let pools: Vec<String> = compiled.resolved.pools.iter().map(|p| p.name.clone()).collect();
    let observed = match read_observed(&text, &observed_file, &name) {
        Ok(mut o) => {
            pact_control::settle::name_units(&mut o, &pools);
            o
        }
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) in '{observed_file}': nothing was planned.", ds.error_count());
            return Ok(1);
        }
    };
    if observed.deployment != name {
        let mut ds = Diagnostics::new();
        ds.push(Diagnostic::error(
            "cli/an-observed-state-of-another-deployment",
            Span::whole_file(observed_file.clone()),
            format!("'{observed_file}' is what was observed of '{}', and the change is to '{name}'.", observed.deployment),
            format!("Give the observed state of '{name}'."),
        ));
        eprint!("{}", ds.render());
        return Ok(1);
    }

    let strangers = pact_control::settle::undeclared(&observed, &pools, observed_file.as_str());
    if !strangers.is_empty() {
        let mut ds = Diagnostics::new();
        ds.extend(strangers);
        eprint!("{}", ds.render());
        eprintln!("{} problem(s) in '{observed_file}': nothing was planned.", ds.error_count());
        return Ok(1);
    }

    let mut rd = compiled.resolved;
    let lock = compiled.lock;
    let generation = generation_of(&observed);
    rd.revision.generation = Some(generation);
    let profile: Vec<Piece> = rd
        .cluster
        .profile
        .as_ref()
        .map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect())
        .unwrap_or_default();
    let renders = pact_render::render(&rd, &lock, &requests, &profile);
    let diff = change::diff(&rd, &lock, &observed);
    let restores = settings(&rd).restores;
    let gate_input = GateInput {
        cat: &cat,
        target: &rd,
        lock: &lock,
        diff: &diff,
        observed: &observed,
        restores: restores.as_deref(),
    };
    let decision = gate::decide(&gate_input);
    let site = match site_of(inv, &cat, &rd, &lock) {
        Ok(site) => site,
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) with the site's bundle: nothing was planned.", ds.error_count());
            return Ok(1);
        }
    };
    let per_class = change::capacity::per_class(&cat, &name);
    // The verb kernel's own signature (foundation handover D10).
    #[allow(clippy::result_large_err)]
    let realise = |pool: &str, verb: &str| agent::realise(&rd, pool, verb, &cat);
    let input = PlanInput {
        target: &rd,
        lock: &lock,
        renders: &renders,
        observed: &observed,
        diff: &diff,
        gate: &decision,
    };
    let plan = match &restores {
        Some(r) => {
            let key_now = gate::key(&gate_input);
            let stored = restore::parse(r).and_then(|(_, digest)| restore::stored_verdict(&cat, &digest));
            restore::plan_with_site(
                &RestoreInput {
                    plan: input,
                    key_now: key_now.as_ref(),
                    stored_key: stored.as_ref(),
                    realise: Some(&realise),
                },
                site.as_ref(),
                per_class.as_ref(),
            )
        }
        None => plan_with(
            &input,
            &Options {
                realise: Some(&realise),
                site,
                per_class,
                ..Options::default()
            },
        ),
    };

    if plan.status == Status::Refused {
        let mut ds = Diagnostics::new();
        ds.borrow_sources_from(&checked.diags);
        let root = format!("{}/", place.root.as_str().trim_end_matches('/'));
        for r in &plan.refusals {
            ds.push(r.to_diagnostic(&root));
        }
        ds.sort();
        eprint!("{}", ds.render());
        eprintln!("{} problem(s) refuse the change of {}.", ds.error_count(), inv.path);
    }
    if inv.json {
        let doc = json!({
            "deployment": name,
            "target": plan.target.to_json(),
            "generation": generation,
            "observed": {
                "taken-at": observed.taken_at,
                "generation-seen": observed.generation_seen,
                "running": observed.running.iter().map(|r| r.short.clone()).collect::<Vec<_>>(),
            },
            "diff": diff.to_json(),
            "plan": plan.to_json(),
        });
        out!("{}", serde_json::to_string_pretty(&doc)?);
    } else {
        report(&name, &observed, generation, &diff, &plan);
    }
    Ok(if plan.status == Status::Refused { 1 } else { 0 })
}

/// Reads a file of one bundle by the path its manifest names.
type BundleReader = dyn Fn(&str) -> Option<Vec<u8>>;

/// What the site holds, on a site with no way out: every `--bundle`
/// folder's manifest, read strictly, its artefacts verified by digest
/// (`change::airgap::site`). `Ok(None)` on a site with a way out.
fn site_of(
    inv: &Invocation,
    cat: &pact_loader::serving::Catalogue,
    rd: &pact_loader::serving::resolved::ResolvedDeployment,
    lock: &pact_loader::serving::lock::Lock,
) -> std::result::Result<Option<change::airgap::Site>, Diagnostics> {
    if !change::airgap::air_gapped(cat, rd) {
        return Ok(None);
    }
    let mut ds = Diagnostics::new();
    let mut bundles: Vec<(Manifest, Utf8PathBuf)> = Vec::new();
    for folder in inv.values_of("--bundle").into_iter().map(Utf8PathBuf::from) {
        let file = folder.join(MANIFEST_FILE);
        let Ok(text) = std::fs::read_to_string(&file) else {
            ds.push(Diagnostic::error(
                "cli/no-such-file",
                Span::whole_file(file.clone()),
                format!("'{file}' cannot be read: '{folder}' is no bundle."),
                "Name a folder `pact bundle` wrote: its `manifest.json` and `artefacts/`.".to_string(),
            ));
            continue;
        };
        match read_manifest(&text) {
            Ok(m) => bundles.push((m, folder)),
            Err(r) => ds.push(r.to_diagnostic(&format!("{folder}/"))),
        }
    }
    if ds.has_errors() {
        return Err(ds);
    }
    let readers: Vec<Box<BundleReader>> = bundles
        .iter()
        .map(|(_, folder)| {
            let folder = folder.clone();
            Box::new(move |from: &str| std::fs::read(folder.join(from)).ok()) as Box<BundleReader>
        })
        .collect();
    let given: Vec<(Manifest, change::airgap::ReadFile)> = bundles.iter().zip(readers.iter()).map(|((m, _), r)| (m.clone(), r.as_ref())).collect();
    match change::airgap::site(cat, rd, lock, &given) {
        Ok(site) => Ok(site),
        Err(refusals) => {
            let root = "";
            for r in refusals {
                ds.push(r.to_diagnostic(root));
            }
            Err(ds)
        }
    }
}

/// The observed state of `file`, each running revision's stored compile
/// output read from the file it names (relative to `file`) and held to be the
/// revision it is filed under ([`pact_control::settle::mismatched`]). A state
/// of another deployment than `wanted` is handed back as it reads: the caller
/// refuses it as that.
pub(super) fn read_observed(text: &str, file: &Utf8Path, wanted: &str) -> std::result::Result<Observed, Diagnostics> {
    let mut ds = Diagnostics::new();
    let mut o = match observed::read(text, file.as_str()) {
        Ok(o) => o,
        Err(found) => {
            ds.extend(found);
            return Err(ds);
        }
    };
    let dir = file.parent().unwrap_or(Utf8Path::new("."));
    for r in &mut o.running {
        let Some(rel) = r.file.clone() else {
            continue;
        };
        let path = dir.join(&rel);
        match std::fs::read_to_string(&path) {
            Ok(t) => match observed::as_json(&t, path.as_str()) {
                Ok(v) => r.compiled = v,
                Err(found) => ds.extend(found),
            },
            Err(_) => ds.push(Diagnostic::error(
                observed::DOES_NOT_READ,
                Span::whole_file(file.to_path_buf()),
                format!("Running revision {} names its compile output as '{rel}', and '{path}' cannot be read.", r.short),
                "Write the revision's `pact compile` output there, or inline it as `compiled:`.".to_string(),
            )),
        }
    }
    if o.deployment == wanted {
        ds.extend(pact_control::settle::mismatched(&o, file.as_str()));
    }
    if ds.has_errors() { Err(ds) } else { Ok(o) }
}

/// The short text report.
fn report(name: &str, observed: &Observed, generation: u64, diff: &Diff, plan: &Plan) {
    let running: Vec<&str> = observed.running.iter().map(|r| r.short.as_str()).collect();
    out!(
        "plan-change {name}: {} → {} at generation {generation}",
        if running.is_empty() { "nothing running".to_string() } else { running.join(", ") },
        plan.target.short
    );
    let classes: Vec<&str> = plan.classes.iter().map(|c| c.word()).collect();
    out!("classes: {}", if classes.is_empty() { "none".to_string() } else { classes.join(" ") });
    out!("changes: {}", diff.changes.len());
    for c in &diff.changes {
        out!("  {}  {} ({})", c.path, c.class.word(), c.bound_at);
    }
    if diff.drift.is_empty() {
        out!("drift: none");
    } else {
        out!("drift: {}", diff.drift.len());
        for d in &diff.drift {
            out!("  {}  {} → {}", d.path, d.family, d.on_drift.word());
        }
    }
    let g = &plan.gate;
    let mut gate = format!("gate: need {}{}, verdict {}", g.need.word(), if g.dark { ", dark" } else { "" }, g.verdict.word());
    if let Some(k) = &g.key {
        gate.push_str(&format!(", key {}", k.digest));
    }
    let held: Vec<&str> = g.held.iter().map(|h| h.workspace.as_str()).collect();
    if !held.is_empty() {
        gate.push_str(&format!(", held for {}", held.join(", ")));
    }
    out!("{gate}");
    let status = match &plan.status {
        Status::Held { at, why } => format!("held at {at}: {why}"),
        other => other.word().to_string(),
    };
    out!(
        "plan: {}{} ({} priority) — {status}",
        plan.kind.word(),
        plan.k.map_or_else(String::new, |k| format!(", k {k}")),
        plan.priority.word()
    );
    if !plan.keeps_true.is_empty() {
        out!("keeps true: {}", plan.keeps_true.join(", "));
    }
    if !plan.flags.is_empty() {
        out!("flags: {}", plan.flags.join(", "));
    }
    for op in &plan.ops {
        let mut line = format!("  {} {}", op.id, op.op.word());
        if let Some(c) = op.class {
            line.push_str(&format!(" {}", c.word()));
        }
        if let (pact_control::change::OpKind::Reserve, Some(g)) = (op.op, op.fence) {
            line.push_str(&format!(" fence {g}"));
        }
        if !op.pools.is_empty() {
            line.push_str(&format!(" [{}]", op.pools.join(", ")));
        }
        if !op.units.is_empty() {
            line.push_str(&format!(" {} unit(s) at {}", op.units.len(), op.revision));
        }
        if !op.steps.is_empty() {
            line.push_str(&format!(" steps {:?}", op.steps));
        }
        if let Some(n) = op.gate {
            line.push_str(&format!(" gate {}{}", n.word(), if op.dark { " dark" } else { "" }));
        }
        if !op.after.is_empty() {
            line.push_str(&format!(" after {}", op.after.join(", ")));
        }
        out!("{line}");
    }
}
