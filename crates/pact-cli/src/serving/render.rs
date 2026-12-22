//! `pact render <deployment folder> --target <t> [--target <t2>…] [--mode m]
//! [--to <folder>]`: compile, then render the set of targets.
//!
//! A target is the name of a render-target record of the catalogue
//! (`records/render-targets/<t>.yaml`); its renderer is the built-in one the
//! record's `renderer:` names. Without `--to`, the render set is printed as
//! JSON. With it, each object is written under `<folder>/<target>/` (YAML
//! through the emitter, text as it stands) with `render.json` beside them, and
//! one line per target is printed. Refusals are printed as diagnostics, and
//! nothing is written.

use anyhow::{Result, bail};
use camino::Utf8Path;
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Catalogue, at, resolve, text_of};
use pact_render::contract::Renderer;
use pact_render::targets::inference_gateway;
use pact_render::{Body, Mode, Piece, Request, TargetRecord};

use super::{Place, compile_one, load};

fn refused(rule: &'static str, message: String, fix: String) -> Diagnostic {
    Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix)
}

/// The deployments of the catalogue on the same cluster whose route `request`
/// would write to match the same calls on the same gateway as this one's, in
/// words; `None` when there is none, or the target is no gateway.
fn same_route(cat: &Catalogue, rd: &ResolvedDeployment, request: &Request) -> Option<String> {
    if request.renderer.id() != inference_gateway::INFERENCE_GATEWAY.id() {
        return None;
    }
    let mine = inference_gateway::route_match(&request.record, rd.route.api.as_deref());
    let text = |n: &Node, path: &str| at(n, path).and_then(text_of);
    let mut others: Vec<String> = resolve::merged(cat)
        .into_iter()
        .filter(|m| !m.is_fixture && m.name != rd.deployment)
        .filter(|m| text(&m.node, "cluster").as_deref() == Some(rd.cluster.name.as_str()))
        .filter(|m| inference_gateway::route_match(&request.record, text(&m.node, "route.api").as_deref()) == mine)
        .map(|m| format!("'{}'", m.name))
        .collect();
    others.sort();
    let (_, kind, path) = &mine;
    (!others.is_empty()).then(|| {
        format!(
            "the route '{}' writes takes every call at {kind} {path} on its gateway, and so would the route of {} on the same cluster: rendered together, one of them gets the calls of all; apply one of them, or hang each from a gateway of its own",
            rd.deployment,
            others.join(", ")
        )
    })
}

pub fn run(path: &Utf8Path, place: &Place, spec_text: &str, builtin_models: &str, targets: &[String], mode: Option<&str>, to: Option<&Utf8Path>) -> Result<i32> {
    let mut said = Diagnostics::new();
    let Some(name) = place.deployment.clone() else {
        said.push(refused(
            "cli/render-needs-a-deployment",
            format!("'{path}' is a catalogue; `pact render` renders one deployment."),
            format!("Name one deployment's folder: `pact render {}/deployments/<name> --target <t>`.", place.root),
        ));
        eprint!("{}", said.render());
        return Ok(2);
    };
    if targets.is_empty() {
        said.push(refused(
            "cli/no-such-target",
            "`pact render` was given no `--target`.".to_string(),
            "Add `--target <name>` for each render-target record to render on.".to_string(),
        ));
        eprint!("{}", said.render());
        return Ok(2);
    }
    let mode = match mode {
        None => None,
        Some(word) => match Mode::from_word(word) {
            Some(m) => Some(m),
            None => {
                said.push(refused(
                    "cli/no-such-mode",
                    format!("'{word}' is not a mode a target renders in."),
                    format!("Write one of: {}.", Mode::ALL.map(Mode::word).join(", ")),
                ));
                eprint!("{}", said.render());
                return Ok(2);
            }
        },
    };
    let checked = load(&place.root, spec_text, builtin_models)?;
    let cat = checked.catalogue();
    let mut requests: Vec<Request> = Vec::new();
    for t in targets {
        let Some(record) = TargetRecord::from_catalogue(&cat, "render-targets", t) else {
            let mut have: Vec<String> = cat.subject("render-targets").map(|m| m.keys().cloned().collect()).unwrap_or_default();
            have.sort();
            said.push(refused(
                "cli/no-such-target",
                format!("The catalogue at '{}' has no render target called '{t}'.", place.root),
                if have.is_empty() {
                    format!("Add `records/render-targets/{t}.yaml` to the catalogue.")
                } else {
                    format!("Name one of its render targets: {}.", have.join(", "))
                },
            ));
            continue;
        };
        let wanted = record.renderer.clone().unwrap_or_default();
        let Some(renderer) = pact_render::renderer(&wanted) else {
            let built: Vec<&str> = pact_render::renderers().iter().map(|r| r.id()).collect();
            said.push(refused(
                "cli/no-renderer-for-target",
                format!(
                    "records/render-targets/{t}.yaml asks for the renderer '{wanted}', which is not built into this `pact`."
                ),
                if built.is_empty() {
                    "This `pact` has no renderer built in.".to_string()
                } else {
                    format!("Write `renderer:` as one of: {}.", built.join(", "))
                },
            ));
            continue;
        };
        let substrate = record
            .substrate
            .as_deref()
            .and_then(|s| TargetRecord::from_catalogue(&cat, "substrates", s));
        requests.push(Request {
            target: t.clone(),
            renderer,
            record,
            substrate,
            mode,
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
            eprintln!("{} problem(s) refuse rendering {path}.", ds.error_count());
            return Ok(1);
        }
    };
    let profile: Vec<Piece> = compiled
        .resolved
        .cluster
        .profile
        .as_ref()
        .map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect())
        .unwrap_or_default();
    let mut set = pact_render::render(&compiled.resolved, &compiled.lock, &requests, &profile);
    // What one render cannot see: another deployment of this catalogue whose
    // route on the same gateway takes the same calls.
    for request in &requests {
        let Some(target) = set.targets.iter().position(|t| t.target == request.target) else { continue };
        let Some(why) = same_route(&cat, &compiled.resolved, request) else { continue };
        eprintln!("note: {why}");
        let loses = &mut set.targets[target].loses;
        loses.push(why);
        loses.sort();
    }
    if set.refused() {
        let mut ds = Diagnostics::new();
        ds.borrow_sources_from(&checked.diags);
        let root = format!("{}/", place.root.as_str().trim_end_matches('/'));
        ds.extend(set.diagnostics(&root));
        ds.sort();
        eprint!("{}", ds.render());
        eprintln!("{} problem(s) refuse rendering {path}.", ds.error_count());
        if to.is_none() {
            out!("{}", serde_json::to_string_pretty(&set.to_json())?);
        }
        return Ok(1);
    }
    let Some(to) = to else {
        out!("{}", serde_json::to_string_pretty(&set.to_json())?);
        return Ok(0);
    };
    if to.exists() && std::fs::read_dir(to)?.next().is_some() {
        bail!("'{to}' is not empty; `pact render --to` writes only into a new or empty folder");
    }
    std::fs::create_dir_all(to)?;
    for t in &set.targets {
        let dir = to.join(&t.target);
        std::fs::create_dir_all(&dir)?;
        for o in &t.objects {
            let file = dir.join(&o.file);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            match &o.body {
                Body::Manifest(v) => std::fs::write(&file, pact_render::yaml::emit(v))?,
                Body::Text { text, .. } => std::fs::write(&file, text)?,
            }
        }
        out!(
            "rendered {} on {} in {} mode: {} object(s), {} op(s), {} unrendered, {} carried — written to {dir}",
            name,
            t.target,
            t.mode.word(),
            t.objects.len(),
            t.ops.len(),
            t.unrendered.len(),
            t.carried.len()
        );
    }
    std::fs::write(to.join("render.json"), format!("{}\n", serde_json::to_string_pretty(&set.to_json())?))?;
    Ok(0)
}
