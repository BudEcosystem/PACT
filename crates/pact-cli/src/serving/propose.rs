//! `pact propose <DEPLOYMENT> [--workspace <W> --traces <T> [--agent <A>]] [--observed <O>] [--describe <F>]… [--profile <P>] [--minimise <TERM>]… [--ledger <L>] [--at <TICK>] [--json]`
//! `pact propose <DEPLOYMENT> [the same inputs] --accept <PROPOSAL> --head <SPEC@LOCK> [--ledger <L> [--into <DIR>]] [--at <TICK>] [--json]`
//!
//! The optimiser interface (docs/102 §7.5; plan §2.2, §4.4). The deployment
//! is compiled as `pact compile` would (a stale lock refuses), its IR built
//! from what is given (the observed state's metrics are what the rewrites'
//! conditions read), the catalogue's rewrite records matched against it,
//! and the candidates ranked by the objective (`--minimise`, most important
//! first) into proposals: each a spec patch with its base, its predictions
//! (each naming its model; never a figure), what it assumes, who merges it,
//! and its evaluation — its cost, change classes, gate and measure plan.
//! `--ledger` leaves out what the ledger holds back at `--at` (a tick, the
//! ledger's seconds; 0 when not given — no clock is read).
//!
//! `--accept <PROPOSAL>` lands one of those proposals by compare-and-swap on
//! `--head` (`<spec>@<lock>`, as a proposal's base is written): the head
//! must be the base it was proposed against (this catalogue's), and the
//! patched document is printed, never written. With `--ledger` and
//! `--into <DIR>`, the outcome is recorded in the ledger and the ledger
//! written to `DIR`, under the ledger's file name; nothing else is written.
//!
//! The IR is keyed by the deployment's digest and the lock `pact compile`
//! labels it with (its own when locked, otherwise the one it would be given
//! now): the revision a running unit carries, which the observed metrics
//! name. `--target` and `--level` are `pact ir`'s and are not read: render
//! legality and a level's view move no proposal. `--accept` re-derives the
//! proposals from the same inputs, so give it the inputs they were made
//! from.
//!
//! Exit 0 with proposals or with none (`nothing to propose`), or with an
//! outcome; 1 when the deployment does not compile, an input does not read,
//! the proposal named is not one, or the outcome is a refusal; 2 when the
//! command was misused. With `--json`, one JSON document on stdout.
//!
//! Owner: slice S4 (phases 5-6). Input and output only: what it decides is
//! `pact_ir`'s (`rewrite::enumerate`, `optimise::{propose, evaluate,
//! accept, record}`).

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use pact_control::Tick;
use pact_control::observed::Observed;
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_ir::build::{Inputs, WorkspaceInput, build};
use pact_ir::ir::{Key, admit};
use pact_ir::optimise::{self, Evidence, Ledger, Outcome, Proposal};
use pact_ir::profile::{self, Profile};
use serde_json::{Value, json};

use super::{Invocation, compile_one, deployment_folder, load};

fn on_the_command_line(rule: &'static str, message: String, fix: String) -> Diagnostic {
    Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix)
}

fn say(ds: Vec<Diagnostic>, code: i32) -> i32 {
    let mut said = Diagnostics::new();
    for d in ds {
        said.push(d);
    }
    eprint!("{}", said.render());
    code
}

fn read(file: &str) -> std::result::Result<String, Box<Diagnostic>> {
    std::fs::read_to_string(file).map_err(|e| {
        Box::new(on_the_command_line("cli/no-such-file", format!("'{file}' cannot be read: {e}."), "Name a file that is there.".to_string()))
    })
}

/// `<spec>@<lock>` (`unlocked` for no lock), as [`Key::text`] writes a
/// revision.
fn key_of(text: &str) -> Option<Key> {
    let (spec, lock) = text.trim().rsplit_once('@')?;
    (spec.starts_with("sha256:") && !lock.is_empty() && !lock.contains('+')).then(|| Key {
        spec: spec.to_string(),
        lock: (lock != "unlocked").then(|| lock.to_string()),
        inputs: None,
    })
}

/// Run `pact propose`.
pub fn run(inv: &Invocation) -> Result<i32> {
    let Some(place) = deployment_folder(inv.path) else {
        return Ok(say(
            vec![on_the_command_line(
                "cli/propose-needs-a-deployment",
                format!("'{}' is not a deployment's folder in a catalogue; `pact propose` proposes changes to one deployment.", inv.path),
                "Name one deployment's folder: `pact propose <catalogue>/deployments/<name>`.".to_string(),
            )],
            2,
        ));
    };
    let name = place.deployment.clone().unwrap_or_default();
    let objective = match optimise::objective(&inv.values_of("--minimise")) {
        Ok(o) => o,
        Err(word) => {
            return Ok(say(
                vec![on_the_command_line(
                    "cli/a-term-that-is-not-one",
                    format!("`--minimise {word}` names nothing `pact propose` can minimise."),
                    "Write cost, energy, devices or latency:<promise word> (`latency:first-reply-within`).".to_string(),
                )],
                2,
            ));
        }
    };
    let now: Tick = match inv.value_of("--at").map(|t| t.trim().parse::<Tick>()) {
        None => 0,
        Some(Ok(t)) => t,
        Some(Err(_)) => {
            return Ok(say(
                vec![on_the_command_line(
                    "cli/a-tick-that-is-not-one",
                    format!("`--at {}` is not a tick.", inv.value_of("--at").unwrap_or_default()),
                    "Write the time to propose at as a whole number of the ledger's seconds: `--at 7200`.".to_string(),
                )],
                2,
            ));
        }
    };
    let accepting = inv.value_of("--accept").map(str::to_string);
    let head = match (&accepting, inv.value_of("--head")) {
        (None, _) => None,
        (Some(_), Some(h)) => match key_of(h) {
            Some(k) => Some(k),
            None => {
                return Ok(say(
                    vec![on_the_command_line(
                        "cli/a-head-that-is-not-a-revision",
                        format!("`--head {h}` does not read as a revision."),
                        "Write the head as a proposal's base is written: `sha256:<spec>@sha256:<lock>` (or `@unlocked`).".to_string(),
                    )],
                    2,
                ));
            }
        },
        (Some(_), None) => {
            return Ok(say(
                vec![on_the_command_line(
                    "cli/an-accept-without-a-head",
                    "`--accept` lands a proposal on the head, and no `--head` was given.".to_string(),
                    "Add `--head <spec@lock>`: the revision the deployment is at now.".to_string(),
                )],
                2,
            ));
        }
    };
    let into = inv.value_of("--into").map(Utf8PathBuf::from);
    let ledger_file = inv.value_of("--ledger").map(str::to_string);
    if into.is_some() && (accepting.is_none() || ledger_file.is_none()) {
        return Ok(say(
            vec![on_the_command_line(
                "cli/nothing-to-write",
                "`--into` writes the ledger with an accept's outcome recorded, and this run records none.".to_string(),
                "Give `--into` with `--accept <proposal>` and `--ledger <file>`, or leave it out.".to_string(),
            )],
            2,
        ));
    }

    // The ledger (a file not there yet is an empty one).
    let ledger = match &ledger_file {
        None => Ledger::default(),
        Some(f) if !Utf8Path::new(f).exists() => Ledger::default(),
        Some(f) => {
            let text = match read(f) {
                Ok(t) => t,
                Err(d) => return Ok(say(vec![*d], 1)),
            };
            match optimise::read_ledger(&text, f) {
                Ok(l) => l,
                Err(ds) => return Ok(say(ds, 1)),
            }
        }
    };

    // The deployment, compiled.
    let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
    let compiled = match compile_one(&checked, &name) {
        Ok(c) => c,
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) refuse proposing changes to {}.", ds.error_count(), inv.path);
            return Ok(1);
        }
    };
    let cat = checked.catalogue();

    // What the IR is built from besides it.
    let observed: Option<Observed> = match inv.value_of("--observed") {
        None => None,
        Some(f) => {
            let text = match read(f) {
                Ok(t) => t,
                Err(d) => return Ok(say(vec![*d], 1)),
            };
            match super::plan_change::read_observed(&text, Utf8Path::new(f), &name).map_err(|d| d.items().to_vec()) {
                Ok(o) if o.deployment != name => {
                    return Ok(say(
                        vec![Diagnostic::error(
                            "cli/an-observed-state-of-another-deployment",
                            Span::whole_file(f),
                            format!("'{f}' is what was observed of '{}', and the proposals are for '{name}'.", o.deployment),
                            format!("Give the observed state of '{name}'."),
                        )],
                        1,
                    ));
                }
                Ok(o) => Some(o),
                Err(ds) => return Ok(say(ds, 1)),
            }
        }
    };
    let profile: Option<Profile> = match inv.value_of("--profile") {
        None => None,
        Some(f) => {
            let text = match read(f) {
                Ok(t) => t,
                Err(d) => return Ok(say(vec![*d], 1)),
            };
            match profile::read(&text, f) {
                Ok(p) => Some(p),
                Err(ds) => return Ok(say(ds, 1)),
            }
        }
    };
    let mut describe = Vec::new();
    for f in inv.values_of("--describe") {
        let text = match read(&f) {
            Ok(t) => t,
            Err(d) => return Ok(say(vec![*d], 1)),
        };
        match pact_control::agent::read_describe(&text, &f) {
            Ok(d) => describe.push(d),
            Err(ds) => return Ok(say(ds, 1)),
        }
    }
    let workspace = match inv.value_of("--workspace") {
        None => None,
        Some(w) => match workspace_of(w, inv.value_of("--traces"), inv.value_of("--agent"), inv.unsafe_spec)? {
            Ok(x) => Some(x),
            Err(code) => return Ok(code),
        },
    };
    let mut inputs = Inputs::new(cat, &compiled.resolved);
    inputs.lock = Some(&compiled.lock);
    inputs.observed = observed.as_ref();
    inputs.profile = profile.as_ref();
    inputs.describe = describe;
    inputs.workspace = workspace.as_ref().map(|(name, node, digest, demands)| WorkspaceInput {
        name: name.clone(),
        node,
        digest: digest.clone(),
        demands: demands.clone(),
    });
    let ir = build(&inputs);
    // What the IR's own invariants refuse is said with the proposals: on such
    // an IR nothing lands alone (every proposal goes to a person).
    let mut not_read = admit(&ir, &optimise::reads_of(&cat));
    not_read.extend(ir.refusals.iter().cloned());
    let metrics = observed.as_ref().map(|o| o.metrics.clone()).unwrap_or_default();
    let candidates = pact_ir::rewrite::enumerate(&ir, &cat, &metrics);

    if let Some(id) = accepting {
        // The proposal as it was made, whatever the ledger says now: the
        // ledger is read again by `accept`, which says when it may land.
        let all = optimise::propose(&ir, &cat, &candidates, &objective, &Ledger::default(), now);
        // The id names the base it was reviewed against: one of the same
        // candidate and patch against another base was proposed against a
        // revision the catalogue is no longer at.
        if !all.iter().any(|p| p.id == id)
            && let Some((stem, reviewed)) = id.rsplit_once('@')
            && let Some(now_p) = all.iter().find(|p| p.id.rsplit_once('@').is_some_and(|(s, _)| s == stem))
        {
            let outcome = Outcome::ProposeAgain {
                why: format!(
                    "'{id}' was proposed against the base {reviewed}; the catalogue is now at {} ({}), where it is '{}' — review it there",
                    now_p.base.text(),
                    now_p.id.rsplit_once('@').map(|(_, b)| b).unwrap_or_default(),
                    now_p.id
                ),
            };
            print_outcome(inv.json, &name, now_p, &head.clone().unwrap_or_default(), &outcome, None)?;
            return Ok(0);
        }
        let Some(p) = all.iter().find(|p| p.id == id) else {
            let ids: Vec<String> = all.iter().map(|p| format!("'{}'", p.id)).collect();
            return Ok(say(
                vec![on_the_command_line(
                    "cli/no-such-proposal",
                    format!("Deployment '{name}' has no proposal '{id}' at {}.", ir.key.text()),
                    if ids.is_empty() { "There is nothing to propose; run `pact propose` without `--accept` to see why.".to_string() } else { format!("Name one of {}.", ids.join(", ")) },
                )],
                1,
            ));
        };
        // A binding or workspace patch's base names the workspace it was made
        // against: the head does too — the workspace given now.
        let mut head = head.unwrap_or_default();
        if p.base.inputs.is_some() {
            head.inputs = optimise::workspace_of_ir(&ir);
        }
        let outcome = optimise::accept(p, &head, &Evidence { catalogue: &checked.authored, cat }, &ledger, now);
        let mut wrote = None;
        if let (Some(dir), Some(file)) = (&into, &ledger_file) {
            let load = optimise::load_of(&cat, &p.patch, &name);
            let next = match optimise::ledger_outcome(&outcome) {
                Some(word) => optimise::record(&ledger, p, &load, word, now),
                None => ledger.clone(),
            };
            let at = dir.join(Utf8Path::new(file).file_name().unwrap_or("ledger.json"));
            std::fs::create_dir_all(dir)?;
            std::fs::write(&at, format!("{}\n", serde_json::to_string_pretty(&next.to_json())?))?;
            wrote = Some(at.to_string());
        }
        print_outcome(inv.json, &name, p, &head, &outcome, wrote.as_deref())?;
        return Ok(if matches!(outcome, Outcome::Refused(_)) { 1 } else { 0 });
    }

    let proposals = optimise::propose(&ir, &cat, &candidates, &objective, &ledger, now);
    let evaluations: Vec<Value> = optimise::evaluate_all(&ir, &cat, &checked.authored, &proposals).iter().map(optimise::Evaluation::to_json).collect();
    if inv.json {
        let list: Vec<Value> = proposals
            .iter()
            .zip(&evaluations)
            .map(|(p, e)| {
                let mut v = p.to_json();
                if let Some(o) = v.as_object_mut() {
                    o.insert("load".into(), json!(optimise::load_of(&cat, &p.patch, &name)));
                    o.insert("evaluation".into(), e.clone());
                    // A proposal its evaluation refuses never lands alone: it
                    // is not shown as one that may.
                    if refused(e) {
                        o.insert("auto-accept".into(), json!(false));
                        if p.auto_accept {
                            o.insert("merged-by".into(), person_of(p));
                        }
                    }
                }
                v
            })
            .collect();
        let out = json!({
            "deployment": name,
            "base": ir.key.revision().to_json(),
            "ir": ir.key.to_json(),
            "minimise": objective.minimise.iter().map(|t| t.word()).collect::<Vec<_>>(),
            "at": now,
            "worth-it-over": optimise::worth_it_over(&cat, &name),
            "candidates": candidates.len(),
            "proposals": list,
            "refusals": pact_control::change::refusals_json(&not_read),
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(0);
    }
    print_text(&name, &ir.key.revision(), &objective, candidates.len(), &proposals, &evaluations, &not_read);
    Ok(0)
}

type LoadedWorkspace = (String, pact_doc::Node, String, Vec<pact_control::demand::Demand>);

/// The workspace at `path` and what its trace says it asks of its models.
fn workspace_of(path: &str, traces: Option<&str>, agent: Option<&str>, unsafe_spec: bool) -> Result<std::result::Result<LoadedWorkspace, i32>> {
    let (node, diags) = crate::load_workspace(Utf8Path::new(path), unsafe_spec)?;
    let Some(node) = node.filter(|_| !diags.has_errors()) else {
        let mut errors = Diagnostics::new();
        errors.borrow_sources_from(&diags);
        for d in diags.items().iter().filter(|d| d.severity == pact_diag::Severity::Error) {
            errors.push(d.clone());
        }
        eprint!("{}", errors.render());
        return Ok(Err(1));
    };
    let trace = match traces {
        None => None,
        Some(f) => {
            let text = match read(f) {
                Ok(t) => t,
                Err(d) => return Ok(Err(say(vec![*d], 1))),
            };
            match pact_control::demand::read_trace(&text, f) {
                Ok(t) => Some(t),
                Err(ds) => return Ok(Err(say(ds, 1))),
            }
        }
    };
    let demands = match pact_control::demand::derive(&node, trace.as_ref(), agent) {
        Ok(d) => d,
        Err(refusals) => {
            let ds = refusals.iter().map(|r| r.to_diagnostic(path)).collect();
            return Ok(Err(say(ds, 1)));
        }
    };
    // The workspace's declared name — what its binding names it by — never
    // the folder it was checked out into.
    let Some(name) = super::workspace_name(&node) else {
        return Ok(Err(say(vec![super::unnamed_workspace(path)], 1)));
    };
    let digest = pact_doc::digest(&node);
    Ok(Ok((name, node, digest, demands)))
}

fn print_outcome(as_json: bool, name: &str, p: &Proposal, head: &Key, outcome: &Outcome, wrote: Option<&str>) -> Result<()> {
    if as_json {
        let out = json!({
            "deployment": name,
            "proposal": p.id,
            "base": p.base.to_json(),
            "head": head.to_json(),
            "outcome": outcome.to_json(),
            "ledger": wrote,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    println!("pact propose --accept: {} on {name}, base {}, head {}", p.id, p.base.text(), head.text());
    match outcome {
        Outcome::Accepted { spec, document, .. } => {
            println!("  accepted: the head was the base; the deployment is now {spec}");
            println!("{document}");
        }
        Outcome::MergedOnto { head, spec, document } => {
            println!("  merged onto {}: the deployment is now {spec}", head.text());
            println!("{document}");
        }
        Outcome::NeedsOwner { merged_by, paths } => {
            println!("  needs its owner ({}): {}", merged_by.word(), if paths.is_empty() { "nothing written".to_string() } else { paths.join(", ") });
        }
        Outcome::ProposeAgain { why } => println!("  propose again: {why}"),
        Outcome::Refused(r) => println!("  refused ({}): {}", r.rule, r.message()),
    }
    if let Some(w) = wrote {
        println!("  ledger written to {w}");
    }
    Ok(())
}

/// Whether an evaluation refuses its proposal.
fn refused(e: &Value) -> bool {
    e.get("refusals").and_then(Value::as_array).is_some_and(|r| !r.is_empty())
}

/// Who merges a proposal when a person must (its level's row's person).
fn person_of(p: &Proposal) -> Value {
    let mut by = optimise::target_of(p.level, p.patch.into);
    if let optimise::MergedBy::FieldOwner { paths } = &mut by {
        *paths = optimise::paths(&p.patch);
    }
    if let optimise::MergedBy::AgentOwner { workspace } = &mut by {
        workspace.clone_from(&p.patch.target);
    }
    by.to_json()
}

fn print_text(name: &str, base: &Key, objective: &optimise::Objective, candidates: usize, proposals: &[Proposal], evaluations: &[Value], not_read: &[pact_ir::Refusal]) {
    let minimising = if objective.minimise.is_empty() {
        "nothing in particular".to_string()
    } else {
        objective.minimise.iter().map(|t| t.word()).collect::<Vec<_>>().join(", ")
    };
    println!("pact propose: {name} at {}, minimising {minimising}", base.text());
    for r in not_read {
        println!("  refused ({}): {}", r.rule, r.message());
    }
    if proposals.is_empty() {
        println!("  nothing to propose ({candidates} candidate(s) from the rewrite records)");
        return;
    }
    println!("  {} proposal(s) from {candidates} candidate(s), best first:", proposals.len());
    for (p, e) in proposals.iter().zip(evaluations) {
        let lands_alone = p.auto_accept && !refused(e);
        let auto = if lands_alone { "auto-accept" } else { "owner merges" };
        let by = if p.auto_accept && !lands_alone { person_of(p)["by"].as_str().unwrap_or_default().to_string() } else { p.merged_by.word().to_string() };
        println!("  {}. {} [{}; {}] {} into {} {}", p.rank, p.id, auto, by, p.level.word(), p.patch.into.word(), p.patch.target);
        println!("     writes: {}", optimise::paths(&p.patch).join(", "));
        if p.predicted.is_empty() {
            println!("     predicted: nothing (fidelity {})", p.fidelity);
        }
        for x in &p.predicted {
            let end = |v: Option<f64>| v.map_or_else(|| "unknown".to_string(), |v| format!("{v}"));
            println!("     predicted {}: {} to {} {} ({}, {})", x.term, end(x.low), end(x.high), x.unit, x.model, x.fidelity);
        }
        println!("     worth: {}", p.worth.map_or_else(|| "unknown".to_string(), |w| format!("{:.1}%", w * 100.0)));
        let words = |k: &str| e.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        println!(
            "     gate: {}{}; transition: {}",
            e.get("gate").and_then(Value::as_str).unwrap_or_default(),
            if e.get("dark").and_then(Value::as_bool) == Some(true) { ", dark" } else { "" },
            if words("transition").is_empty() { "none".to_string() } else { words("transition") }
        );
        if let Some(rs) = e.get("refusals").and_then(Value::as_array) {
            for r in rs {
                println!("     refused ({}): {}", r.get("rule").and_then(Value::as_str).unwrap_or_default(), r.get("fact").and_then(Value::as_str).unwrap_or_default());
            }
        }
        for a in &p.assumes {
            println!("     assumes {a}");
        }
    }
}
