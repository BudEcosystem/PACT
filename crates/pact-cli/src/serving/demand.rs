//! `pact demand <WORKSPACE> [--traces <FILE>] [--agent <A>] [--against <DEPLOYMENT|CATALOGUE>] [--model <ROW>] [--into <DEPLOYMENT>] [--json]`
//!
//! What a workspace asks of its models, derived from the workspace and an
//! eval trace (docs/101 §5.1): the promises its agents imply, request sizes,
//! turns and the p95 gap, reuse, totals, requirements and residency — and
//! never the volume, which is the host's. `--against` a deployment folder
//! compiles it (a stale lock refused as `pact compile` refuses it) and
//! compares each kept cache with the gap between turns, counts its rounds
//! and holds its requirements; `--against` a catalogue binds each demand
//! against its rows (`--model` names one) and, with a trace, says what a run of
//! it costs on that row (`figures::bill`), reported and never held to
//! anything. `--into` writes a deployment's `expects.yaml`, keeping the
//! host's `arrivals:`.
//!
//! Owner: slice S1 (phases 3-4). Input and output only: what it decides is
//! `pact_control::demand`'s and `pact_control::figures`'s.

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use pact_control::Refusal;
use pact_control::demand::derive::{Derived, derive_all};
use pact_control::demand::trace::{TRACE_DOES_NOT_READ, Trace, read_trace};
use pact_control::demand::{CacheComparison, Spread, against, cache, expects, spread};
use pact_control::figures::bill::{Costs, traced};
use pact_control::figures::curve::money_text;
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_loader::policy::{FileKind, Policy};
use serde_json::{Map, Value, json};

use super::{Invocation, compile_one, deployment_folder, load, place_of};

/// What every demand says of volume.
const VOLUME: &str = "the host's: how often requests arrive is in neither the tree nor the trace, so `pact demand` never \
                      writes it; write `arrivals:` in deployments/<d>/expects.yaml";

/// The rule `--into` is refused under when the deployment writes its own load.
const WRITTEN_IN_THE_DEPLOYMENT: &str = "cli/a-demand-written-in-the-deployment";

fn command_line(rule: &'static str, message: String, fix: String) -> Diagnostic {
    Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix)
}

fn say(d: Diagnostic, code: i32) -> i32 {
    let mut said = Diagnostics::new();
    said.push(d);
    eprint!("{}", said.render());
    code
}

/// One demand, with what it was compared against.
struct Report {
    derived: Derived,
    cache: Vec<CacheComparison>,
    not_counted: Vec<String>,
    offered: std::collections::BTreeMap<String, String>,
    bind: Option<pact_control::figures::BindReport>,
    /// What a traced run costs on the row it was bound against; `None` with no
    /// trace, or against no catalogue.
    costs: Option<Costs>,
}

/// What `derived`'s traced runs cost on `row` of `cat`.
fn costs(derived: &Derived, trace: &Trace, cat: &pact_loader::serving::Catalogue, row: &str) -> Costs {
    if derived.demand.requests.is_empty() {
        let why = derived.unknown.get("requests").cloned().unwrap_or_default();
        return Costs::Unknown { reason: why };
    }
    if row == pact_control::demand::derive::UNPINNED {
        return Costs::Unknown { reason: "the agent names no model; name a row with `--model`".into() };
    }
    let Some(priced) = cat.model(row) else {
        return Costs::Unknown { reason: format!("the catalogue has no row '{row}'") };
    };
    let runs = trace.runs.iter().filter(|r| Some(&r.agent) == derived.demand.agent.as_ref());
    traced(priced.get("cost"), runs, &pact_loader::serving::quantities(cat.schema))
}

/// Run `pact demand`. Exit 0 done, 1 refused or problems found (diagnostics
/// on stderr), 2 the command was misused; with `--json`, one JSON document on
/// stdout and nothing else.
pub fn run(inv: &Invocation) -> Result<i32> {
    let traces = inv.value_of("--traces");
    let agent = inv.value_of("--agent");
    let against_path = inv.value_of("--against").map(Utf8Path::new);
    let model = inv.value_of("--model");
    let into = inv.value_of("--into").map(Utf8Path::new);
    let against_place = against_path.map(place_of);
    if model.is_some() && !matches!(&against_place, Some(Some(p)) if p.deployment.is_none()) {
        return Ok(say(
            command_line(
                "cli/a-model-with-nothing-to-bind-against",
                "`--model` names a row to bind against, and no catalogue was given with `--against`.".into(),
                "Add `--against <CATALOGUE>`, or leave `--model` out.".into(),
            ),
            2,
        ));
    }
    if let (Some(path), Some(None)) = (against_path, &against_place) {
        return Ok(say(
            command_line(
                "cli/nothing-to-compare-against",
                format!("'{path}' is neither a host's catalogue nor one of its deployments' folders."),
                "Give `--against` a deployment's folder (`<catalogue>/deployments/<d>`) or a catalogue's.".into(),
            ),
            2,
        ));
    }
    if into.is_some() && traces.is_none() {
        return Ok(say(
            command_line(
                "cli/nothing-to-write",
                "`--into` writes what a trace measured, and no trace was given.".into(),
                "Add `--traces <FILE>`, the trace of the workspace's last eval run.".into(),
            ),
            2,
        ));
    }
    let into_place = match into {
        None => None,
        Some(p) => match deployment_folder(p) {
            Some(place) => Some((p, place)),
            None => {
                return Ok(say(
                    command_line(
                        "cli/into-needs-a-deployment",
                        format!("'{p}' is not a deployment's folder of a host's catalogue."),
                        "Give `--into` a deployment's folder: `<catalogue>/deployments/<d>`.".into(),
                    ),
                    2,
                ));
            }
        },
    };

    // The workspace, loaded clean.
    let (node, diags) = crate::load_workspace(inv.path, inv.unsafe_spec)?;
    let Some(workspace) = node.filter(|_| !diags.has_errors()) else {
        let mut errors = Diagnostics::new();
        errors.borrow_sources_from(&diags);
        for d in diags.items().iter().filter(|d| d.severity == pact_diag::Severity::Error) {
            errors.push(d.clone());
        }
        eprint!("{}", errors.render());
        eprintln!("{} problem(s) in {}: `pact demand` reads a workspace that loads clean.", errors.error_count(), inv.path);
        return Ok(1);
    };
    let digest = pact_doc::digest(&workspace);

    // The trace.
    let trace = match traces {
        None => None,
        Some(file) => {
            let text = match std::fs::read_to_string(file) {
                Ok(t) => t,
                Err(e) => {
                    return Ok(say(
                        Diagnostic::error(
                            TRACE_DOES_NOT_READ,
                            Span::whole_file(file),
                            format!("The trace '{file}' cannot be read: {e}."),
                            "Give `--traces` the trace file of the workspace's last eval run.".to_string(),
                        ),
                        1,
                    ));
                }
            };
            match read_trace(&text, file) {
                Ok(t) => Some(t),
                Err(ds) => {
                    let mut said = Diagnostics::new();
                    said.extend(ds);
                    eprint!("{}", said.render());
                    return Ok(1);
                }
            }
        }
    };

    let derived = match derive_all(&workspace, trace.as_ref(), agent) {
        Ok(d) => d,
        Err(refusals) => return Ok(refuse(&refusals)),
    };
    let mut reports: Vec<Report> = derived
        .into_iter()
        .map(|derived| Report { derived, cache: Vec::new(), not_counted: Vec::new(), offered: Default::default(), bind: None, costs: None })
        .collect();

    // Against a deployment or a catalogue.
    let mut against_name = None;
    if let Some(Some(place)) = &against_place {
        let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
        match &place.deployment {
            Some(name) => {
                let compiled = match compile_one(&checked, name) {
                    Ok(c) => c,
                    Err(ds) => {
                        eprint!("{}", ds.render());
                        eprintln!("{} problem(s) refuse compiling {name}.", ds.error_count());
                        return Ok(1);
                    }
                };
                let cat = checked.catalogue();
                for r in &mut reports {
                    r.not_counted = against::rounds(&mut r.derived.demand, &compiled.resolved, &cat);
                    r.cache = cache::compare(&r.derived.demand, &compiled.resolved, Some(&cat));
                    r.offered = against::requirements(&r.derived.demand, &compiled.resolved, &cat);
                }
                against_name = Some(format!("the deployment '{name}'"));
            }
            None => {
                if checked.diags.has_errors() {
                    eprint!("{}", checked.diags.render());
                    eprintln!("{} problem(s) in {}: nothing is bound against it.", checked.diags.error_count(), place.root);
                    return Ok(1);
                }
                let cat = checked.catalogue();
                for r in &mut reports {
                    let bound = pact_control::figures::bind(&r.derived.demand, &cat, model);
                    let row = bound.row.as_deref().unwrap_or(&r.derived.demand.model);
                    r.costs = trace.as_ref().map(|t| costs(&r.derived, t, &cat, row));
                    r.bind = Some(bound);
                }
                against_name = Some(format!("the catalogue at '{}'", place.root));
            }
        }
    }

    // Into a deployment's expects.yaml.
    let mut wrote = None;
    if let Some((path, place)) = &into_place {
        if reports.len() != 1 {
            let named: Vec<String> = reports.iter().map(|r| label(&r.derived)).collect();
            return Ok(say(
                command_line(
                    "cli/into-needs-one-demand",
                    format!(
                        "`--into` writes one deployment's load, and the workspace makes {} demands: {}.",
                        reports.len(),
                        named.join("; ")
                    ),
                    "Name the agent whose model the deployment serves with `--agent`.".into(),
                ),
                2,
            ));
        }
        let name = place.deployment.clone().unwrap_or_default();
        let folder = place.root.join("deployments").join(&name);
        let deployment_file = settings_file(&folder, "deployment").unwrap_or_else(|| folder.join("deployment.yaml"));
        if let Ok(text) = std::fs::read_to_string(&deployment_file)
            && let Ok(doc) = pact_doc::parse_yaml(&text, &deployment_file)
            && doc.get("expects").is_some()
        {
            let span = pact_loader::serving::span_of(&doc, "expects").unwrap_or_else(|| Span::whole_file(deployment_file.clone()));
            return Ok(say(
                Diagnostic::error(
                    WRITTEN_IN_THE_DEPLOYMENT,
                    span,
                    format!(
                        "'{deployment_file}' writes `expects:` itself, so `pact demand --into {path}` would \
                         write a second load for one deployment. The load is derived, and only its \
                         `arrivals:` is the host's."
                    ),
                    format!(
                        "Move `expects.arrivals` into `deployments/{name}/expects.yaml` (as `arrivals:`), take \
                         `expects:` out of the deployment's own file, and run `pact demand --into` again."
                    ),
                ),
                1,
            ));
        }
        let existing = settings_file(&folder, "expects");
        let expects_file = existing.clone().unwrap_or_else(|| folder.join("expects.yaml"));
        let host = match &existing {
            Some(file) => match std::fs::read_to_string(file).ok().and_then(|text| pact_doc::parse_yaml(&text, file).ok()) {
                Some(doc) => doc.get("arrivals").cloned(),
                None => {
                    return Ok(say(
                        Diagnostic::error(
                            "cli/an-expects-that-does-not-read",
                            Span::whole_file(expects_file.clone()),
                            format!("'{expects_file}' does not read, so the host's `arrivals:` in it cannot be kept."),
                            "Fix the file, or remove it to write it afresh.".to_string(),
                        ),
                        1,
                    ));
                }
            },
            None => None,
        };
        let mut text = expects::yaml(&reports[0].derived.demand, Some(&digest), host.as_ref());
        if expects_file.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && let Ok(doc) = pact_doc::parse_yaml(&text, &expects_file)
        {
            text = serde_json::to_string_pretty(&doc.to_json())? + "\n";
        }
        std::fs::write(&expects_file, text)?;
        wrote = Some(expects_file.to_string());
    }

    let runs = trace.as_ref().map(|t| t.runs.len());
    if inv.json {
        out!("{}", serde_json::to_string_pretty(&as_json(&reports, &digest, runs, against_name.as_deref(), wrote.as_deref()))?);
    } else {
        print_text(&reports, &digest, runs, traces, against_name.as_deref(), wrote.as_deref());
    }
    Ok(0)
}

/// The file of `folder` that writes the setting `name`, in any form of a
/// settings file the loader reads (`.yaml`, `.yml`, `.json`).
fn settings_file(folder: &Utf8Path, name: &str) -> Option<Utf8PathBuf> {
    let policy = Policy::default();
    let mut files: Vec<Utf8PathBuf> = folder
        .read_dir_utf8()
        .ok()?
        .filter_map(|e| Some(e.ok()?.into_path()))
        .filter(|f| f.file_stem() == Some(name) && policy.file_kind(f) == FileKind::Structured && f.is_file())
        .collect();
    files.sort();
    files.into_iter().next()
}

/// Refusals as diagnostics on stderr; exit 1.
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

fn label(d: &Derived) -> String {
    format!("'{}' on {}", d.demand.agent.clone().unwrap_or_default(), d.demand.model)
}

fn as_json(reports: &[Report], digest: &str, runs: Option<usize>, against: Option<&str>, wrote: Option<&str>) -> Value {
    let demands: Vec<Value> = reports
        .iter()
        .map(|r| {
            let mut v = r.derived.demand.to_json();
            if let Value::Object(m) = &mut v {
                m.insert("unknown".into(), json!(r.derived.unknown));
                m.insert("gap-mean-seconds".into(), json!(r.derived.gap_mean_seconds));
                m.insert("runs".into(), json!(r.derived.runs));
                if against.is_some() {
                    m.insert("cache".into(), Value::Array(r.cache.iter().map(cache::to_json).collect()));
                    m.insert("rounds-not-counted".into(), json!(r.not_counted));
                    m.insert("requirements-against".into(), json!(r.offered));
                }
                if let Some(b) = &r.bind {
                    let mut refused_on = b.refused_on.clone();
                    refused_on.sort();
                    m.insert(
                        "bind".into(),
                        json!({
                            "agent": b.agent,
                            "row": b.row,
                            "binds": b.binds,
                            "provisional": b.provisional,
                            "provisional-on": b.provisional_on,
                            "pessimistic": b.pessimistic,
                            "optimistic": b.optimistic,
                            "refused-on": refused_on,
                            "would-bind": b.would_bind,
                        }),
                    );
                }
                if let Some(c) = &r.costs {
                    let said = match c {
                        Costs::Known { typical, most, currency } => json!({"typical": typical, "most": most, "currency": currency}),
                        Costs::Unknown { reason } => json!({"unknown": reason}),
                    };
                    m.insert("costs".into(), said);
                }
            }
            v
        })
        .collect();
    let mut out = Map::new();
    out.insert("workspace".into(), json!(reports.first().map(|r| r.derived.demand.workspace.clone())));
    out.insert("digest".into(), json!(digest));
    out.insert("runs".into(), json!(runs));
    out.insert("volume".into(), json!(VOLUME));
    out.insert("against".into(), json!(against));
    out.insert("demands".into(), Value::Array(demands));
    out.insert("into".into(), json!(wrote));
    Value::Object(out)
}

fn spread_text(s: &Spread) -> String {
    format!(
        "at-least {}, typical {}, p95 {}, at-most {} ({} measured)",
        spread::figure(s.at_least),
        spread::figure(s.typical),
        spread::figure(s.p95),
        spread::figure(s.at_most),
        s.samples
    )
}

fn print_text(reports: &[Report], digest: &str, runs: Option<usize>, traces: Option<&str>, against: Option<&str>, wrote: Option<&str>) {
    let workspace = reports.first().map(|r| r.derived.demand.workspace.clone()).unwrap_or_default();
    match (runs, traces) {
        (Some(n), Some(file)) => out!("Demand of the workspace '{workspace}' ({digest}), from {n} run(s) of {file}."),
        _ => out!("Demand of the workspace '{workspace}' ({digest}): no trace, so only what the tree says."),
    }
    for r in reports {
        let d = &r.derived.demand;
        out!("");
        let model = if d.model == pact_control::demand::derive::UNPINNED {
            "unpinned (PACT picks it by `needs:`)".to_string()
        } else {
            d.model.clone()
        };
        out!("{} — model: {model}", d.agent.clone().unwrap_or_default());
        for (word, value) in &d.promises {
            if d.implied.contains(word) {
                out!("  promise       {word}: {value} — implied by `feel:`, so a verdict on it is provisional");
            } else {
                out!("  promise       {word}: {value}");
            }
        }
        if let Some(why) = r.derived.unknown.get("promises") {
            out!("  promise       unknown: {why}");
        }
        match d.requests.first() {
            Some(shape) => {
                out!("  in            text-tokens: {}", spread_text(&shape.input));
                if let Some(s) = &shape.images {
                    out!("  in            images: {}", spread_text(s));
                }
                if let Some(s) = &shape.audio_seconds {
                    out!("  in            audio-seconds: {}", spread_text(s));
                }
                out!("  out           text-tokens: {}", spread_text(&shape.output));
            }
            None => out!("  requests      unknown: {}", r.derived.unknown.get("requests").cloned().unwrap_or_default()),
        }
        match &d.turns {
            Some(t) => {
                let bound = r.derived.steps_at_most.map(|n| format!(", under steps-at-most {n}")).unwrap_or_default();
                out!("  turns         per session: {}{bound}", spread_text(&t.per_session));
                if t.gap_seconds.samples > 0 {
                    let mean = r.derived.gap_mean_seconds.map(|m| format!("; the mean is {}", spread::seconds((m * 1000.0).round() / 1000.0))).unwrap_or_default();
                    out!(
                        "  turn gap      p95 {} (what `turns.gap` is written as) — at-least {}, typical {}, at-most {}{mean}",
                        spread::seconds(t.gap_seconds.p95),
                        spread::seconds(t.gap_seconds.at_least),
                        spread::seconds(t.gap_seconds.typical),
                        spread::seconds(t.gap_seconds.at_most),
                    );
                }
            }
            None => out!("  turns         unknown: {}", r.derived.unknown.get("turns").cloned().unwrap_or_default()),
        }
        match &d.reuse {
            Some(s) => out!("  reuse         shared-prefix-tokens: {}", spread_text(s)),
            None => out!("  reuse         unknown: {}", r.derived.unknown.get("reuse").cloned().unwrap_or_default()),
        }
        if let Some(why) = r.derived.unknown.get("totals") {
            out!("  totals        unknown: {why}");
        } else {
            out!(
                "  totals        {} input tokens without reuse, {} with the shared prefix reused (docs/26 §6)",
                d.totals.input_without_reuse, d.totals.input_with_reuse
            );
        }
        for (k, s) in &d.rounds {
            out!("  round         {k}: {}", spread_text(s));
        }
        for why in &r.not_counted {
            out!("  round         not counted — {why}");
        }
        for (word, value) in &d.requirements {
            if word == "steps-at-most" {
                continue; // printed with the turns it bounds
            }
            if word == "allow-egress" {
                if value == "none" {
                    out!("  residency     allow-egress: none — no pool outside the host's own machines may serve it");
                } else {
                    out!("  residency     allow-egress: {value}");
                }
                continue;
            }
            match r.offered.get(word) {
                Some(offered) => out!("  needs         {word}: {offered}"),
                None => out!("  needs         {word}: {value}"),
            }
        }
        if let Some(region) = &d.residency {
            out!("  residency     data stays in {region}");
        }
        out!("  volume        {VOLUME}");
        if let Some(a) = against {
            out!("  against       {a}");
        }
        for c in &r.cache {
            out!("  cache         {} — {}", c.keep, c.says);
            for (tier, time) in &c.tiers {
                match time {
                    Some(t) => out!("                  tier {tier}: the shared prefix reads back in {t}"),
                    None => out!("                  tier {tier}: the time to read the shared prefix back is unknown"),
                }
            }
        }
        if let Some(c) = r.cache.first() {
            out!("  prefix reuse  {}", c.prefix_reuse);
        }
        if let Some(b) = &r.bind {
            let row = b.row.clone().unwrap_or_else(|| "any row".into());
            out!("  binds         {row}: {}", if b.binds { "yes" } else { "no" });
            // Two reasons a verdict is provisional: a promise implied by
            // `feel:` was compared, or a figure is held at a statistic that
            // does not keep the promise's (D12), said word by word from the
            // bound that decides.
            let d = &r.derived.demand;
            if b.provisional && d.implied.iter().any(|w| d.promises.contains_key(w)) {
                out!("                  provisional: a promise it rests on is implied by `feel:`");
            }
            let deciding = if b.pessimistic["decides"] == Value::Bool(true) { &b.pessimistic } else { &b.optimistic };
            for word in &b.provisional_on {
                match deciding["verdicts"][word.as_str()]["statistic"]["says"].as_str() {
                    Some(says) => out!("                  provisional on: {word} — {says}"),
                    None => out!("                  provisional on: {word}"),
                }
            }
            for why in &b.refused_on {
                out!("                  refused on: {why}");
            }
            if let Some(w) = &b.would_bind {
                out!("                  would bind: {w}");
            }
        }
        match &r.costs {
            Some(Costs::Known { typical, most, currency }) => out!(
                "  costs         a run: typical {}, at most {}, every prompt token at the input price (a trace does not say what a provider's cache billed)",
                money_text(*typical, currency),
                money_text(*most, currency),
            ),
            Some(Costs::Unknown { reason }) => out!("  costs         unknown: {reason}"),
            None => {}
        }
    }
    if let Some(path) = wrote {
        out!("");
        out!("Wrote {path}: `requests:` and `turns:` from the trace; `arrivals:` is the host's.");
    }
}
