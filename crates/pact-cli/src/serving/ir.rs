//! `pact ir <DEPLOYMENT> [--workspace <W> --traces <T> [--agent <A>]] [--observed <O>] [--describe <F>]… [--profile <P>] [--target <T>]… [--level <L>] [--into <DIR>] [--json]`
//!
//! The optimiser IR of one deployment (docs/102 §7.1–§7.3, §7.6; plan §2.2,
//! §4.1): a level-by-level summary with counts and every refusal, or with
//! `--json` the whole IR; `--level` lists (or, with `--json`, keeps) only the
//! nodes of one level; `--into DIR` writes the artefact
//! `ir-<spec>-<lock>.json`, checked against this rebuild when it is there
//! already.
//!
//! Owner: slice S1 (phases 5-6). Input and output only: what it decides is
//! `pact_ir`'s.
//!
//! The deployment is compiled as `pact compile` compiles it (an error in its
//! inputs, or a stale lock, refuses it); it is rendered on every `--target`
//! (a render-target record of the catalogue), so the IR says what renders
//! where; with `--workspace` and `--traces` the workspace's demand is derived
//! as `pact demand` derives it; `--observed`, each `--describe` and
//! `--profile` are read strictly. The IR is keyed by the deployment's digest
//! and the lock `pact compile` labels the revision with — its own when it is
//! locked, otherwise the one `pact check --lock` would write, which is also
//! what its rendered objects and observed metrics name — so `pact ir` and
//! `pact propose` give one key for one revision (integration, S4-R3).
//!
//! `--into DIR` writes `DIR/ir-<spec 12 hex>-<lock 12 hex>.json` and
//! nothing else. When the file is there already, the cache is checked, never
//! trusted: an IR this `pact` does not read is refused
//! (`ir/an-ir-this-consumer-does-not-read`), and one whose bytes are not
//! this rebuild's is refused (`ir/a-cached-ir-that-is-not-its-key`) and left
//! as it is.
//!
//! Exit 0 when the IR carries no refusal, 1 when it does (each on stderr as
//! a diagnostic) or an input did not read, 2 when the command was misused.

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_ir::build::{Inputs, WorkspaceInput, build};
use pact_ir::ir::{self, A_CACHED_IR_THAT_IS_NOT_ITS_KEY, EdgeKind, Ir, Level, Reads, Versions};
use pact_ir::{Refusal, profile};
use pact_render::{Piece, Request, TargetRecord};
use serde_json::Value;

use super::{Invocation, compile_one, deployment_folder, load, on_targets};

fn command_line(rule: &'static str, message: String, fix: String) -> Diagnostic {
    Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix)
}

fn say(ds: Vec<Diagnostic>, code: i32) -> i32 {
    let mut said = Diagnostics::new();
    said.extend(ds);
    eprint!("{}", said.render());
    code
}

/// The text of `file`, or the diagnostic `rule` saying it cannot be read.
fn read(file: &str, rule: &'static str, what: &str) -> std::result::Result<String, Vec<Diagnostic>> {
    std::fs::read_to_string(file).map_err(|e| {
        vec![Diagnostic::error(rule, Span::whole_file(file), format!("The {what} '{file}' cannot be read: {e}."), format!("Name the {what}'s file."))]
    })
}

pub fn run(inv: &Invocation) -> Result<i32> {
    let Some(place) = deployment_folder(inv.path) else {
        return Ok(say(
            vec![command_line(
                "cli/ir-needs-a-deployment",
                format!("'{}' is not a deployment's folder of a host's catalogue.", inv.path),
                "Name one deployment's folder: `pact ir <catalogue>/deployments/<name>`.".to_string(),
            )],
            2,
        ));
    };
    let name = place.deployment.clone().unwrap_or_default();
    let level = match inv.value_of("--level") {
        None => None,
        Some(word) => match Level::from_word(word) {
            Some(l) => Some(l),
            None => {
                return Ok(say(
                    vec![command_line(
                        "cli/no-such-level",
                        format!("'{word}' is not a level of the IR."),
                        format!("Write one of: {}.", Level::WORDS.join(", ")),
                    )],
                    2,
                ));
            }
        },
    };
    let workspace_path = inv.value_of("--workspace").map(Utf8PathBuf::from);
    let traces = inv.value_of("--traces");
    let agent = inv.value_of("--agent");
    if workspace_path.is_some() != traces.is_some() || (agent.is_some() && workspace_path.is_none()) {
        return Ok(say(
            vec![command_line(
                "cli/ir-needs-a-workspace-and-its-trace",
                "`pact ir` reads an agent's side from a workspace and the trace of its last eval run, given together.".to_string(),
                "Give both `--workspace <W>` and `--traces <T>` (and `--agent <A>` only with them), or neither.".to_string(),
            )],
            2,
        ));
    }

    let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
    let cat = checked.catalogue();

    // The targets, each a render-target record of the catalogue.
    let mut misuse = Vec::new();
    let mut requests: Vec<Request> = Vec::new();
    for t in inv.values_of("--target") {
        let Some(record) = TargetRecord::from_catalogue(&cat, "render-targets", &t) else {
            let mut have: Vec<String> = cat.subject("render-targets").map(|m| m.keys().cloned().collect()).unwrap_or_default();
            have.sort();
            misuse.push(command_line(
                "cli/no-such-target",
                format!("The catalogue at '{}' has no render target called '{t}'.", place.root),
                format!("Name one of its render targets: {}.", if have.is_empty() { "none is recorded".to_string() } else { have.join(", ") }),
            ));
            continue;
        };
        let wanted = record.renderer.clone().unwrap_or_default();
        let Some(renderer) = pact_render::renderer(&wanted) else {
            misuse.push(command_line(
                "cli/no-renderer-for-target",
                format!("records/render-targets/{t}.yaml asks for the renderer '{wanted}', which is not built into this `pact`."),
                "Write `renderer:` as one this `pact` has built in.".to_string(),
            ));
            continue;
        };
        let substrate = record.substrate.as_deref().and_then(|s| TargetRecord::from_catalogue(&cat, "substrates", s));
        requests.push(Request { target: t.clone(), renderer, record, substrate, mode: None });
    }
    if !misuse.is_empty() {
        return Ok(say(misuse, 2));
    }

    let compiled = match compile_one(&checked, &name).and_then(|c| on_targets(&checked, &name, c, &inv.values_of("--target"))) {
        Ok(c) => c,
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) refuse building the IR of {}.", ds.error_count(), inv.path);
            return Ok(1);
        }
    };
    let rd = &compiled.resolved;
    let renders = (!requests.is_empty()).then(|| {
        let profile: Vec<Piece> = rd.cluster.profile.as_ref().map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect()).unwrap_or_default();
        pact_render::render(rd, &compiled.lock, &requests, &profile)
    });

    // The agent's side: the workspace, loaded clean, and its demand.
    let mut problems: Vec<Diagnostic> = Vec::new();
    let workspace = match &workspace_path {
        None => None,
        Some(w) => {
            let (node, diags) = crate::load_workspace(w, inv.unsafe_spec)?;
            match node.filter(|_| !diags.has_errors()) {
                Some(n) => Some(n),
                None => {
                    eprint!("{}", diags.render());
                    eprintln!("{} problem(s) in {w}: `pact ir` reads a workspace that loads clean.", diags.error_count());
                    return Ok(1);
                }
            }
        }
    };
    let mut demands = Vec::new();
    if let (Some(ws), Some(file)) = (&workspace, traces) {
        match read(file, pact_control::demand::trace::TRACE_DOES_NOT_READ, "trace").and_then(|t| pact_control::demand::read_trace(&t, file)) {
            Err(ds) => problems.extend(ds),
            Ok(trace) => match pact_control::demand::derive(ws, Some(&trace), agent) {
                Ok(d) => demands = d,
                Err(refusals) => {
                    let mut said = Diagnostics::new();
                    for r in &refusals {
                        said.push(r.to_diagnostic(""));
                    }
                    eprint!("{}", said.render());
                    return Ok(1);
                }
            },
        }
    }
    let observed = match inv.value_of("--observed") {
        None => None,
        Some(file) => match read(file, pact_control::observed::DOES_NOT_READ, "observed state").and_then(|t| super::plan_change::read_observed(&t, camino::Utf8Path::new(file), &name).map_err(|d| d.items().to_vec())) {
            Err(ds) => {
                problems.extend(ds);
                None
            }
            Ok(o) if o.deployment != name => {
                problems.push(Diagnostic::error(
                    "cli/an-observed-state-of-another-deployment",
                    Span::whole_file(file),
                    format!("'{file}' is what was observed of '{}', and the IR is of '{name}'.", o.deployment),
                    format!("Give the observed state of '{name}'."),
                ));
                None
            }
            Ok(o) => Some(o),
        },
    };
    let mut describe = Vec::new();
    for file in inv.values_of("--describe") {
        match read(&file, pact_control::agent::DESCRIBE_DOES_NOT_READ, "describe output").and_then(|t| pact_control::agent::read_describe(&t, &file)) {
            Err(ds) => problems.extend(ds),
            Ok(d) => describe.push(d),
        }
    }
    let profile = match inv.value_of("--profile") {
        None => None,
        Some(file) => match read(file, profile::DOES_NOT_READ, "profile").and_then(|t| profile::read(&t, file)) {
            Err(ds) => {
                problems.extend(ds);
                None
            }
            Ok(p) => Some(p),
        },
    };
    if !problems.is_empty() {
        let n = problems.len();
        let code = say(problems, 1);
        eprintln!("{n} problem(s) in the inputs: nothing was built.");
        return Ok(code);
    }

    let mut inputs = Inputs::new(checked.catalogue(), rd);
    inputs.lock = Some(&compiled.lock);
    inputs.renders = renders.as_ref();
    inputs.observed = observed.as_ref();
    inputs.describe = describe;
    inputs.profile = profile.as_ref();
    if let (Some(ws), Some(path)) = (&workspace, &workspace_path) {
        // The workspace's declared name — what its binding names it by —
        // never the folder it was checked out into.
        let Some(ws_name) = super::workspace_name(ws) else {
            return Ok(say(vec![super::unnamed_workspace(path.as_str())], 1));
        };
        inputs.workspace = Some(WorkspaceInput { name: ws_name, node: ws, digest: pact_doc::canonical::digest(ws), demands });
    }
    let ir = build(&inputs);
    let bytes = format!("{}\n", serde_json::to_string_pretty(&ir.to_json())?);

    // The artefact, written or checked.
    let mut refusals: Vec<Refusal> = ir.refusals.clone();
    let mut wrote = None;
    if let Some(dir) = inv.value_of("--into").map(Utf8Path::new) {
        let file = dir.join(ir.key.artefact_name());
        match std::fs::read(&file) {
            Ok(cached) => {
                let unread = unreadable(&cached, &ir, &Reads::with_plugins("pact ir", &checked.catalogue()));
                if !unread.is_empty() {
                    refusals.extend(unread);
                } else if cached != bytes.as_bytes() {
                    refusals.push(
                        Refusal::new(
                            A_CACHED_IR_THAT_IS_NOT_ITS_KEY,
                            format!("'{file}' is the IR of '{name}' under the key {}, and its bytes are not this rebuild's", ir.key.text()),
                            "an artefact that is exactly what its key builds",
                            "a file that differs from the rebuild",
                            format!("Remove '{file}' and run `pact ir --into {dir}` again; an artefact is checked against its key, never trusted."),
                        )
                        .on(file.to_string()),
                    );
                } else {
                    wrote = Some(format!("the IR is already at {file}, byte for byte"));
                }
            }
            Err(_) => {
                std::fs::create_dir_all(dir)?;
                std::fs::write(&file, &bytes)?;
                wrote = Some(format!("the IR is written to {file}"));
            }
        }
    }

    if inv.json {
        let mut v = ir.to_json();
        if let (Some(l), Some(Value::Array(nodes))) = (level, v.get_mut("nodes")) {
            nodes.retain(|n| n.get("level").and_then(Value::as_str) == Some(l.word()));
        }
        out!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        out_raw!("{}", text(&ir, level));
        if let Some(w) = &wrote {
            out!("{w}");
        }
    }
    if refusals.is_empty() {
        return Ok(0);
    }
    let mut said = Diagnostics::new();
    said.borrow_sources_from(&checked.diags);
    let root = format!("{}/", place.root.as_str().trim_end_matches('/'));
    for r in &refusals {
        // A refusal of the profile names no file inside the IR (the IR names
        // a profile by its content): it is pointed at the file given here.
        let r = match (&r.at, inv.value_of("--profile")) {
            (None, Some(file)) if r.rule == ir::A_PROFILE_OF_ANOTHER_ENGINE => r.clone().at(file.to_string()),
            (None, _) => r.clone().at(format!("deployments/{name}/deployment.yaml")),
            _ => r.clone(),
        };
        said.push(r.to_diagnostic(&root));
    }
    said.sort();
    eprint!("{}", said.render());
    eprintln!("{} refusal(s) in the IR of {}.", refusals.len(), inv.path);
    Ok(1)
}

/// The refusals of a cached artefact this `pact` does not read: its IR
/// version, and each namespace it states, held to what this build reads —
/// its own namespaces and every plugin namespace the catalogue's
/// engine-plugin records register (`ir::admit`). Bytes that are no IR at
/// all are an IR this `pact` does not read.
fn unreadable(cached: &[u8], rebuilt: &Ir, reads: &Reads) -> Vec<Refusal> {
    let Ok(v) = serde_json::from_slice::<Value>(cached) else {
        return vec![Refusal::new(
            ir::AN_IR_THIS_CONSUMER_DOES_NOT_READ,
            "The cached artefact is not an IR's JSON",
            "an IR `pact ir` wrote",
            "bytes that do not read as JSON",
            "Remove the file and run `pact ir --into` again.",
        )];
    };
    let mut shell = Ir::new(rebuilt.deployment.clone(), rebuilt.key.clone());
    shell.versions = Versions {
        ir: v.pointer("/versions/ir").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
        namespaces: v
            .pointer("/versions/namespaces")
            .and_then(Value::as_object)
            .map(|m| m.iter().filter_map(|(k, n)| Some((k.clone(), u32::try_from(n.as_u64()?).ok()?))).collect())
            .unwrap_or_default(),
    };
    ir::admit(&shell, reads)
}

/// The summary: a head line, one line per level with its nodes counted by
/// op, the hyperedges counted by kind, the lowerings and choices; with a
/// level, that level's nodes one per line.
fn text(ir: &Ir, level: Option<Level>) -> String {
    let mut out = format!(
        "{}: the optimiser IR, keyed by {}, digest {}\n",
        ir.deployment,
        ir.key.text(),
        ir.digest()
    );
    for l in Level::ALL {
        let nodes = ir.at_level(l);
        if nodes.is_empty() {
            continue;
        }
        let mut ops: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for n in &nodes {
            *ops.entry(n.op.as_str()).or_insert(0) += 1;
        }
        let status = l.status().map(|s| s.word()).unwrap_or("unknown");
        out.push_str(&format!(
            "{} ({status}): {} node(s) — {}\n",
            l.word(),
            nodes.len(),
            ops.iter().map(|(op, n)| format!("{op} {n}")).collect::<Vec<_>>().join(", ")
        ));
    }
    let mut kinds: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for h in &ir.hyperedges {
        *kinds.entry(h.kind.word()).or_insert(0) += 1;
    }
    let order: Vec<&str> = EdgeKind::ALL.iter().map(|k| k.word()).filter(|k| kinds.contains_key(k)).collect();
    out.push_str(&format!(
        "hyperedges: {}{}\n",
        ir.hyperedges.len(),
        if order.is_empty() { String::new() } else { format!(" — {}", order.iter().map(|k| format!("{k} {}", kinds[k])).collect::<Vec<_>>().join(", ")) }
    ));
    out.push_str(&format!("lowerings: {}, choices: {}, refusals: {}\n", ir.lowerings.len(), ir.choices.len(), ir.refusals.len()));
    if let Some(l) = level {
        for n in ir.at_level(l) {
            out.push_str(&format!("  {} {}{}\n", n.id, n.op, n.kind.as_deref().map(|k| format!(" ({k})")).unwrap_or_default()));
        }
    }
    out
}
