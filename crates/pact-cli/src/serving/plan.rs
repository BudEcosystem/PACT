//! `pact plan <CATALOGUE> --demand <FILE> | (--workspace <W> --traces <T> --agent <A>) [--model <ROW>] [--cluster <C>] [--prefer cheapest|fastest|balanced] [--to <DIR>] [--json]`
//!
//! A recommended deployment for a demand (docs/101 §11 phase 5; plan §2.2,
//! §4.5): the winner's draft and every candidate weighed, with why it won or
//! lost and each predicted figure with the model that worked it out. It
//! never binds: no row's `served-by`, no binding and no measurement is
//! written, and `--to DIR` writes only `DIR/deployment.yaml` (never over a
//! file that is there).
//!
//! The demand is `pact demand --json`'s output (`--demand`), or derived here
//! from a workspace and its trace as `pact demand` derives it. Its volume is
//! the host's and is never read or written. `--model` names the row to serve
//! (the demand's own model when it is a row of the catalogue); `--agent`
//! picks one demand of several. `--prefer` defaults to `balanced`.
//!
//! Owner: slice S5 (phases 5-6). Input and output only: what it decides is
//! `pact_ir::plan`'s and `pact_ir::predict`'s.

use anyhow::Result;
use camino::Utf8Path;
use pact_control::Refusal;
use pact_control::demand::Demand;
use pact_control::demand::trace::{TRACE_DOES_NOT_READ, read_trace};
use pact_diag::{Diagnostic, Diagnostics, Severity, Span};
use pact_ir::plan::{PlanRequest, Prefer, Recommendation, read_demands, recommend, shown_range, value_of};
use serde_json::{Value, json};

use super::{Invocation, place_of};

fn command_line(rule: &'static str, message: String, fix: String) -> Diagnostic {
    Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix)
}

fn say(d: Diagnostic, code: i32) -> i32 {
    let mut said = Diagnostics::new();
    said.push(d);
    eprint!("{}", said.render());
    code
}

fn refuse(refusals: &[Refusal]) -> i32 {
    let mut said = Diagnostics::new();
    for r in refusals {
        let mut d = r.to_diagnostic("");
        d.span = Span::new("the command line", 1, 1, 0, 0);
        said.push(d);
    }
    eprint!("{}", said.render());
    1
}

/// Run `pact plan`. Exit 0 a deployment is recommended, 1 nothing is (every
/// loss is printed) or the inputs were refused, 2 the command was misused;
/// with `--json`, one JSON document on stdout and nothing else.
pub fn run(inv: &Invocation) -> Result<i32> {
    let demand_file = inv.value_of("--demand");
    let workspace = inv.value_of("--workspace");
    let traces = inv.value_of("--traces");
    let agent = inv.value_of("--agent");
    let Some(place) = place_of(inv.path).filter(|p| p.deployment.is_none()) else {
        return Ok(say(
            command_line(
                "cli/not-a-catalogue",
                format!("'{}' is not a host's catalogue (a folder holding `catalog.yaml`).", inv.path),
                "Give `pact plan` the catalogue's folder: `pact plan <CATALOGUE> --demand <FILE>`.".into(),
            ),
            2,
        ));
    };
    match (demand_file, workspace) {
        (Some(_), Some(_)) | (None, None) => {
            return Ok(say(
                command_line(
                    "cli/a-plan-with-no-demand",
                    "`pact plan` plans for one demand: give `--demand <FILE>`, or `--workspace <W> --traces <T> --agent <A>`, \
                     not both and not neither."
                        .into(),
                    "Write the demand with `pact demand <W> --traces <T> --json > demand.json` and give `--demand demand.json`."
                        .into(),
                ),
                2,
            ));
        }
        (None, Some(_)) if traces.is_none() || agent.is_none() => {
            return Ok(say(
                command_line(
                    "cli/a-plan-with-no-demand",
                    "`--workspace` derives the demand from a trace, for one agent: `--traces` and `--agent` go with it.".into(),
                    "Add `--traces <FILE> --agent <A>`.".into(),
                ),
                2,
            ));
        }
        _ => {}
    }
    let prefer = match inv.value_of("--prefer") {
        None => Prefer::Balanced,
        Some(w) => match Prefer::from_word(w) {
            Some(p) => p,
            None => {
                return Ok(say(
                    command_line(
                        "cli/a-preference-that-does-not-read",
                        format!("`--prefer {w}` is not a preference."),
                        format!("Write one of {}.", Prefer::WORDS.join(", ")),
                    ),
                    2,
                ));
            }
        },
    };

    // The catalogue, loaded as `pact check` loads it, and clean.
    let mut sd = Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(inv.spec_text, &mut sd);
    if sd.has_errors() {
        eprint!("{}", sd.render());
        anyhow::bail!("cannot check against a broken specification");
    }
    let root = place.root.as_path();
    let mut loaded = Diagnostics::new();
    let node = pact_loader::Loader::new(root)
        .load(root, &mut loaded)
        .unwrap_or_else(|| pact_doc::Node::null(Span::whole_file(root.join("catalog.yaml"))));
    loaded.sort();
    let base = pact_loader::serving::check_loaded(root, node.clone(), loaded, &schema, inv.builtin_models);
    if base.diags.has_errors() {
        eprint!("{}", base.diags.render());
        eprintln!(
            "{} problem(s) in {}: `pact plan` composes from a catalogue that checks clean.",
            base.diags.error_count(),
            root
        );
        return Ok(1);
    }

    // The demand.
    let demands = match demand_file {
        Some(file) => {
            let text = match std::fs::read_to_string(file) {
                Ok(t) => t,
                Err(e) => {
                    return Ok(say(
                        Diagnostic::error(
                            pact_ir::plan::A_DEMAND_THAT_DOES_NOT_READ,
                            Span::whole_file(file),
                            format!("The demand '{file}' cannot be read: {e}."),
                            "Give `--demand` what `pact demand <W> --traces <T> --json` printed.".to_string(),
                        ),
                        1,
                    ));
                }
            };
            match read_demands(&text, file) {
                Ok(d) => d,
                Err(ds) => {
                    let mut said = Diagnostics::new();
                    said.extend(ds);
                    eprint!("{}", said.render());
                    return Ok(1);
                }
            }
        }
        None => match derive(inv, workspace.unwrap_or_default(), traces.unwrap_or_default(), agent)? {
            Ok(d) => d,
            Err(code) => return Ok(code),
        },
    };
    let mut chosen: Vec<Demand> = demands.into_iter().filter(|d| agent.is_none_or(|a| d.agent.as_deref() == Some(a))).collect();
    if chosen.len() != 1 {
        let (message, fix) = if chosen.is_empty() {
            (
                format!("The demand has no agent called '{}'.", agent.unwrap_or_default()),
                "Name an agent the demand was derived for with `--agent`.".to_string(),
            )
        } else {
            let agents: Vec<String> = chosen.iter().map(|d| format!("'{}'", d.agent.clone().unwrap_or_default())).collect();
            (
                format!("The demand holds {} demands ({}), and a plan is for one.", chosen.len(), agents.join(", ")),
                "Pick one with `--agent <A>`.".to_string(),
            )
        };
        return Ok(say(command_line("cli/a-plan-with-no-demand", message, fix), 2));
    }
    let demand = chosen.remove(0);
    let model = inv.value_of("--model").map(str::to_string).unwrap_or_else(|| demand.model.clone());

    let req = PlanRequest {
        catalogue: &node,
        schema: &schema,
        builtin_models: inv.builtin_models,
        demand: &demand,
        model,
        cluster: inv.value_of("--cluster").map(str::to_string),
        prefer,
    };
    let rec = recommend(&req);
    if rec.considered.is_empty() && !rec.refusals.is_empty() {
        return Ok(refuse(&rec.refusals));
    }

    // `--to DIR`: the draft, and nothing else.
    let mut wrote = None;
    if let (Some(dir), Some(draft)) = (inv.value_of("--to").map(Utf8Path::new), &rec.draft) {
        let file = dir.join("deployment.yaml");
        if file.exists() {
            return Ok(say(
                command_line(
                    "cli/a-draft-over-a-file",
                    format!("'{file}' is there already, and `pact plan` never writes over a deployment."),
                    "Give `--to` a folder with no `deployment.yaml` in it.".into(),
                ),
                1,
            ));
        }
        std::fs::create_dir_all(dir)?;
        std::fs::write(&file, draft)?;
        wrote = Some(file.to_string());
    }

    if inv.json {
        let mut v = rec.to_json();
        if let Value::Object(m) = &mut v {
            m.insert("prefer".into(), json!(prefer.word()));
            m.insert("demand".into(), json!({"workspace": demand.workspace, "agent": demand.agent, "model": demand.model}));
            m.insert("wrote".into(), json!(wrote));
        }
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        print!("{}", text(&rec, prefer, &demand, wrote.as_deref()));
    }
    if !rec.refusals.is_empty() {
        refuse(&rec.refusals);
    }
    Ok(if rec.chosen.is_some() && rec.refusals.is_empty() { 0 } else { 1 })
}

/// The demand of `--workspace`, `--traces` and `--agent`, derived as
/// `pact demand` derives it; `Err(code)` when it could not be.
fn derive(inv: &Invocation, workspace: &str, traces: &str, agent: Option<&str>) -> Result<Result<Vec<Demand>, i32>> {
    let (node, diags) = crate::load_workspace(Utf8Path::new(workspace), inv.unsafe_spec)?;
    let Some(ws) = node.filter(|_| !diags.has_errors()) else {
        let mut errors = Diagnostics::new();
        errors.borrow_sources_from(&diags);
        for d in diags.items().iter().filter(|d| d.severity == Severity::Error) {
            errors.push(d.clone());
        }
        eprint!("{}", errors.render());
        eprintln!("{} problem(s) in {workspace}: `pact plan` reads a workspace that loads clean.", errors.error_count());
        return Ok(Err(1));
    };
    let text = match std::fs::read_to_string(traces) {
        Ok(t) => t,
        Err(e) => {
            return Ok(Err(say(
                Diagnostic::error(
                    TRACE_DOES_NOT_READ,
                    Span::whole_file(traces),
                    format!("The trace '{traces}' cannot be read: {e}."),
                    "Give `--traces` the trace file of the workspace's last eval run.".to_string(),
                ),
                1,
            )));
        }
    };
    let trace = match read_trace(&text, traces) {
        Ok(t) => t,
        Err(ds) => {
            let mut said = Diagnostics::new();
            said.extend(ds);
            eprint!("{}", said.render());
            return Ok(Err(1));
        }
    };
    match pact_control::demand::derive(&ws, Some(&trace), agent) {
        Ok(d) => Ok(Ok(d)),
        Err(refusals) => Ok(Err(refuse(&refusals))),
    }
}

/// The recommendation as text: the winner and its draft, then every
/// candidate weighed, in the considered order, with why it won or lost and
/// each predicted figure with the model that predicted it.
pub fn text(rec: &Recommendation, prefer: Prefer, demand: &Demand, wrote: Option<&str>) -> String {
    let mut out = String::new();
    let who = match &demand.agent {
        Some(a) => format!("'{a}' of '{}'", demand.workspace),
        None => format!("'{}'", demand.workspace),
    };
    out.push_str(&format!("pact plan: {} for {who}, preferring {}\n", rec.model, prefer.word()));
    out.push_str(
        "It recommends and never binds: no row's `served-by`, no binding and no measurement is written.\n\
         Every figure below is a prediction naming its model, or a price naming its record.\n\n",
    );
    match rec.chosen.and_then(|i| rec.considered.get(i)) {
        Some(w) => {
            out.push_str(&format!("Recommended: {}\n", value_of(w)));
            for p in &w.predicted {
                out.push_str(&format!("  {}: {} — {} ({})\n", p.term, shown_range(p.low, p.high), p.model, p.fidelity));
            }
        }
        None => out.push_str("Nothing is recommended: no way of serving checks, may be bound and keeps every promise. Each loss is below.\n"),
    }
    out.push_str(&format!("\nConsidered ({}), by package, engine, cluster, class and layout:\n", rec.considered.len()));
    for c in &rec.considered {
        out.push_str(&format!("  {}  {}\n", if c.won { "won " } else { "lost" }, value_of(c)));
        for b in &c.because {
            out.push_str(&format!("        {b}\n"));
        }
        if !c.rules.is_empty() {
            let mut rules = c.rules.clone();
            rules.sort();
            rules.dedup();
            out.push_str(&format!("        rules: {}\n", rules.join(", ")));
        }
    }
    if let Some(draft) = &rec.draft {
        match wrote {
            Some(file) => out.push_str(&format!("\nThe draft, written to {file} (nothing is bound):\n")),
            None => out.push_str("\nThe draft (write it with `--to <DIR>`; nothing is bound):\n"),
        }
        for line in draft.lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
}
