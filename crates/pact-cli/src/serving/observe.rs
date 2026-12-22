//! `pact observe <DEPLOYMENT> --target <T> --objects <FOLDER> [--json]`
//!
//! The observed slice a target's renderer reads back from the objects in a
//! folder (docs/102 §8.6) — the target's objects, or the folder `pact render
//! --to` wrote (its `<target>/` folder is read): every `.yaml`, `.yml` and
//! `.json` file under it is
//! one object of the target (a manifest), every other file one text object;
//! the target is a render-target record of the deployment's catalogue, and
//! its built-in renderer's `observe` reads them. What it prints is the
//! observed-state file's `observed-version`, `deployment`, `units`, `co-writers`, `splits`,
//! `gateway-replicas` and `fields` (with `--json`), ready to be laid into an
//! observed state (`pact_control::observed`), each unit by its id where the
//! target holds only its label; without it, one line per unit. An observed
//! state also needs `taken-at`, `running` and `capacity`, which no target's
//! objects say.
//!
//! Exit 0 done; 1 an object that does not read (diagnostics on stderr); 2
//! the command misused (no deployment folder, no `--target`, no
//! `--objects`, a target the catalogue lacks).
//!
//! Owner: slice S6 (phases 3-4). Input and output only: what it decides
//! is the renderer's and `pact_control`'s.

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_render::{Body, Object, TargetRecord};
use serde_json::{Value, json};

use super::{Invocation, load, place_of};

fn misused(rule: &'static str, message: String, fix: String) -> i32 {
    let mut said = Diagnostics::new();
    said.push(Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix));
    eprint!("{}", said.render());
    2
}

/// Every file under `dir`, relative to it, sorted by path.
fn files(dir: &Utf8Path) -> Result<Vec<Utf8PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(here) = stack.pop() {
        for e in std::fs::read_dir(&here)? {
            let e = e?;
            let Ok(path) = Utf8PathBuf::from_path_buf(e.path()) else { continue };
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(dir) {
                out.push(rel.to_path_buf());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The kind of a file that lists where members answer, as records name it.
const ENDPOINTS_FILE: &str = "endpoints-file";

/// The objects of `dir` as the target's: a manifest from each YAML or JSON
/// file (its `kind` and `metadata.name`), a text object from each other
/// file. Problems are diagnostics, one per file that does not read.
///
/// The endpoints file a target of machines writes is no manifest: it holds
/// `endpoints:` alone, and is read as the object of that kind where the
/// target's record lists one ([`ENDPOINTS_FILE`]), named by its file.
fn objects(dir: &Utf8Path, deployment: &str, target: &str, record: &TargetRecord, said: &mut Diagnostics) -> Result<Vec<Object>> {
    let mut out = Vec::new();
    for rel in files(dir)? {
        let path = dir.join(&rel);
        let text = std::fs::read_to_string(&path)?;
        let structured = matches!(rel.extension(), Some("yaml" | "yml" | "json"));
        if !structured {
            let name = rel.file_name().unwrap_or(rel.as_str()).to_string();
            out.push(Object {
                id: format!("{deployment}#{target}/text/{rel}"),
                target: target.to_string(),
                kind: "text".to_string(),
                name,
                file: rel.to_string(),
                // Read back by what its lines say, never by its type.
                body: Body::Text {
                    media_type: "text/plain".to_string(),
                    text,
                },
            });
            continue;
        }
        let value = match pact_control::observed::as_json(&text, path.as_str()) {
            Ok(v) => v,
            Err(ds) => {
                for d in ds {
                    said.push(d);
                }
                continue;
            }
        };
        let kind = value.get("kind").and_then(Value::as_str).map(str::to_string);
        let name = value.pointer("/metadata/name").and_then(Value::as_str).map(str::to_string);
        let lists_endpoints = record.objects.values().any(|o| o.kind == ENDPOINTS_FILE)
            && value.as_object().is_some_and(|o| o.len() == 1 && o.contains_key("endpoints"));
        let (kind, name) = if lists_endpoints {
            (Some(ENDPOINTS_FILE.to_string()), rel.file_stem().map(str::to_string))
        } else {
            (kind, name)
        };
        let (Some(kind), Some(name)) = (kind, name) else {
            said.push(Diagnostic::error(
                "cli/an-object-that-does-not-read",
                Span::whole_file(path.as_str()),
                format!("'{path}' is not an object of a target: it has no `kind` and `metadata.name`."),
                "Give `pact observe` the objects the target holds, one per file, as the target returns them.".to_string(),
            ));
            continue;
        };
        out.push(Object {
            id: format!("{deployment}#{target}/{kind}/{name}"),
            target: target.to_string(),
            kind,
            name,
            file: rel.to_string(),
            body: Body::Manifest(value),
        });
    }
    Ok(out)
}

/// Run `pact observe`.
pub fn run(inv: &Invocation) -> Result<i32> {
    let path = inv.path;
    let Some(place) = place_of(path).filter(|p| p.deployment.is_some()) else {
        return Ok(misused(
            "cli/observe-needs-a-deployment",
            format!("'{path}' is not one deployment's folder of a catalogue; `pact observe` reads one deployment's objects back."),
            "Name one deployment's folder: `pact observe <catalogue>/deployments/<name> --target <t> --objects <folder>`.".to_string(),
        ));
    };
    let deployment = place.deployment.clone().unwrap_or_default();
    let Some(target) = inv.value_of("--target").map(str::to_string) else {
        return Ok(misused(
            "cli/no-such-target",
            "`pact observe` was given no `--target`.".to_string(),
            "Add `--target <name>`: the render-target record whose objects these are.".to_string(),
        ));
    };
    let Some(mut dir) = inv.value_of("--objects").map(Utf8PathBuf::from) else {
        return Ok(misused(
            "cli/observe-needs-objects",
            "`pact observe` was given no `--objects`.".to_string(),
            "Add `--objects <folder>`: the target's objects, one per file.".to_string(),
        ));
    };
    if !dir.is_dir() {
        return Ok(misused(
            "cli/observe-needs-objects",
            format!("'{dir}' is not a folder."),
            "Give `--objects` the folder the target's objects were written to.".to_string(),
        ));
    }
    // The folder `pact render --to` wrote: its `render.json` beside one
    // folder per target.
    if dir.join("render.json").is_file() && dir.join(&target).is_dir() {
        dir = dir.join(&target);
    }
    let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
    let cat = checked.catalogue();
    let Some(record) = TargetRecord::from_catalogue(&cat, "render-targets", &target) else {
        let mut have: Vec<String> = cat.subject("render-targets").map(|m| m.keys().cloned().collect()).unwrap_or_default();
        have.sort();
        return Ok(misused(
            "cli/no-such-target",
            format!("The catalogue at '{}' has no render target called '{target}'.", place.root),
            if have.is_empty() {
                format!("Add `records/render-targets/{target}.yaml` to the catalogue.")
            } else {
                format!("Name one of its render targets: {}.", have.join(", "))
            },
        ));
    };
    let wanted = record.renderer.clone().unwrap_or_default();
    let Some(renderer) = pact_render::renderer(&wanted) else {
        return Ok(misused(
            "cli/no-renderer-for-target",
            format!("records/render-targets/{target}.yaml asks for the renderer '{wanted}', which is not built into this `pact`."),
            "Write `renderer:` as one this `pact` has built in.".to_string(),
        ));
    };
    let mut said = Diagnostics::new();
    let objects = objects(&dir, &deployment, &target, &record, &mut said)?;
    if said.has_errors() {
        eprint!("{}", said.render());
        eprintln!("{} object(s) of '{dir}' do not read.", said.error_count());
        return Ok(1);
    }
    let mut slice = renderer.observe(&objects, &record);
    // A target carries a unit's id as a label; the id is what an observed
    // state, and a plan, name it by.
    let declared = super::merged_of(&checked, &deployment)
        .and_then(|m| m.node.get("pools").and_then(pact_doc::Node::as_map).map(|p| p.keys().cloned().collect()))
        .unwrap_or_default();
    pact_control::settle::unit_ids(&deployment, &mut slice.units, &declared);
    if inv.json {
        let mut v = pact_control::observed::slice_json(&slice);
        if let Some(o) = v.as_object_mut() {
            let mut out = serde_json::Map::new();
            out.insert("observed-version".into(), json!(pact_control::observed::OBSERVED_VERSION));
            out.insert("deployment".into(), json!(deployment));
            out.extend(std::mem::take(o));
            v = Value::Object(out);
        }
        out!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(0);
    }
    out!("observed {deployment} on {target}: {} object(s), {} unit(s)", objects.len(), slice.units.len());
    for u in &slice.units {
        let word = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".to_string());
        let num = |v: Option<i64>| v.map_or_else(|| "-".to_string(), |n| n.to_string());
        out!(
            "  unit {} pool {} revision {} generation {} role {} replicas {} ready {}{}",
            u.unit,
            word(&u.pool),
            word(&u.revision),
            u.generation.map_or_else(|| "-".to_string(), |g| g.to_string()),
            word(&u.role),
            num(u.replicas),
            num(u.ready),
            if u.drained { " drained" } else { "" }
        );
    }
    for (name, state) in &slice.co_writers {
        out!("  co-writer {name} {}", state.word());
    }
    for (name, share) in &slice.split_shares {
        out!("  split {name} {share}");
    }
    for (replica, generation) in &slice.gateway_replicas {
        out!("  gateway replica {replica} generation {}", generation.map_or_else(|| "unknown".to_string(), |g| g.to_string()));
    }
    Ok(0)
}
