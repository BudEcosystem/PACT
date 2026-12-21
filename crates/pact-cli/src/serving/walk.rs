//! `pact walk <DEPLOYMENT> [--json]`
//!
//! the walker's plan of one deployment (docs/102 §6.6, §6.8): every hop, how it is dispatched, how each member is chosen, what each hop bills, and what the walker cannot carry.
//!
//! Owner: slice S2 (phases 3-4). Input and output only: what it decides
//! is `pact_control`'s.
//!
//! The deployment is compiled as `pact compile` compiles it (an error in its
//! inputs, or a stale lock, refuses the walk). The plan is
//! [`pact_control::walker::plan::plan_with`], given what the scorer records
//! say; then the plan is held to every walker build the catalogue records
//! (`records/gateways/<w>.yaml` writing `kernel-members:`), each refusal
//! naming the record. A catalogue that records no walker build holds the
//! plan to nothing.
//!
//! Without `--json`: a head line, one line per hop (its member, and the
//! fields it sets in each request), one per scorer, the billing, and each
//! refusal as a diagnostic on stderr. With `--json`: the plan
//! ([`pact_control::walker::WalkPlan::to_json`]) and nothing else on stdout.
//! Exit 0 when the plan has no refusal, 1 when it has, 2 when the command
//! was misused.

use anyhow::Result;
use pact_control::walker::{self, DispatchPlan, FieldSet, WalkPlan};
use pact_diag::{Diagnostic, Diagnostics, Span};

use super::{Invocation, compile_one, deployment_folder, load};

fn source_text(f: &FieldSet) -> String {
    let v = f.source.to_json();
    let value = v
        .get(f.source.word())
        .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string))
        .unwrap_or_default();
    format!("{} = {} {}", f.pointer, f.source.word(), value)
}

fn sets(label: &str, sets: &[FieldSet]) -> String {
    if sets.is_empty() {
        return String::new();
    }
    format!("; {label}: {}", sets.iter().map(source_text).collect::<Vec<_>>().join(", "))
}

/// One line per hop, then the scorers and what is billed.
pub fn text(plan: &WalkPlan) -> String {
    let mut out = format!(
        "{}: the walker routes within {}{}{}, {} hop(s)\n",
        plan.deployment,
        plan.revision,
        plan.api.as_deref().map(|a| format!(", api {a}")).unwrap_or_default(),
        plan.starts_at.as_deref().map(|s| format!(", starting at {s}")).unwrap_or_default(),
        plan.hops.len()
    );
    for h in &plan.hops {
        let how = match &h.dispatch {
            DispatchPlan::Local => "local".to_string(),
            DispatchPlan::StageContract { request, token_from } => {
                format!("stage contract{}; token from {token_from}", sets("request", request))
            }
            DispatchPlan::Protocol {
                connector,
                member,
                producer,
                consumer,
                copy,
                member_facts,
                on_producer_failure,
                failure_call,
            } => {
                let mut s = format!("{} over {connector}", member.word());
                s.push_str(&sets("producer", producer));
                s.push_str(&sets("consumer", consumer));
                if let Some((from, to)) = copy {
                    s.push_str(&format!("; copy {from} -> {to}"));
                }
                if !member_facts.is_empty() {
                    s.push_str(&format!(
                        "; member facts: {}",
                        member_facts.iter().map(|(f, probe, ptr, per)| format!("{f} = {probe} {ptr} per {per}")).collect::<Vec<_>>().join(", ")
                    ));
                }
                s.push_str(&format!("; on producer failure: {on_producer_failure}"));
                if let Some(call) = failure_call {
                    s.push_str(&format!(" by {}", call.shape.word()));
                    if let pact_control::agent::CallShape::Http { method, path, body } = &call.shape {
                        s.push_str(&format!(" {method} {path}"));
                        s.push_str(&sets("body", body));
                    }
                }
                s
            }
        };
        out.push_str(&format!(
            "hop {}: {} on {} -> {} on {}{}, pairs within {}: {how}{}\n",
            h.id,
            h.from_work,
            h.from_pool,
            h.to_work,
            h.to_pool,
            h.carries.as_deref().map(|c| format!(", carries {c}")).unwrap_or_default(),
            h.pairs_within,
            h.bills.as_deref().map(|b| format!("; bills {b}")).unwrap_or_default(),
        ));
    }
    for c in &plan.choosers {
        out.push_str(&format!(
            "scorer {}: {}{}{}{}\n",
            c.scorer,
            c.how,
            c.at.as_deref().map(|a| format!(", at {a}")).unwrap_or_default(),
            c.by_pool.as_deref().map(|p| format!(", by pool {p}")).unwrap_or_default(),
            c.within.as_deref().map(|w| format!(", within {w}")).unwrap_or_default(),
        ));
    }
    if let Some(f) = &plan.picker_fallback {
        out.push_str(&format!("when the picker is down: {f}\n"));
    }
    let billed: Vec<String> = plan.billing.iter().map(|(q, n)| format!("{q} by {n} step(s)")).collect();
    out.push_str(&format!("billed: {}\n", if billed.is_empty() { "nothing".to_string() } else { billed.join(", ") }));
    out
}

/// Run `pact walk`. Exit 0 done, 1 refused or problems found (diagnostics on
/// stderr), 2 the command was misused; with `--json`, one JSON document on
/// stdout and nothing else.
pub fn run(inv: &Invocation) -> Result<i32> {
    let mut said = Diagnostics::new();
    let Some(place) = deployment_folder(inv.path) else {
        said.push(Diagnostic::error(
            "cli/walk-needs-a-deployment",
            Span::new("the command line", 1, 1, 0, 0),
            format!("'{}' is not one deployment's folder of a catalogue; `pact walk` plans one deployment.", inv.path),
            "Name one deployment's folder: `pact walk <catalogue>/deployments/<name>`.",
        ));
        eprint!("{}", said.render());
        return Ok(2);
    };
    let name = place.deployment.clone().unwrap_or_default();
    let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
    let compiled = match compile_one(&checked, &name) {
        Ok(c) => c,
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) refuse walking {}.", ds.error_count(), inv.path);
            return Ok(1);
        }
    };
    let rd = &compiled.resolved;
    let cat = checked.catalogue();
    let mut plan = walker::plan::plan_with(rd, &walker::plan::scorers(&cat, rd));
    let kinds = walker::plan::kinds(rd);
    let mut builds: Vec<(&String, &pact_doc::Node)> = cat
        .subject("gateways")
        .into_iter()
        .flatten()
        .filter(|(_, e)| e.node.get("kernel-members").is_some())
        .map(|(n, e)| (n, &e.node))
        .collect();
    builds.sort_by(|a, b| a.0.cmp(b.0));
    for (build, record) in builds {
        let at = format!("records/gateways/{build}.yaml");
        plan.refusals
            .extend(walker::carry::carriable_with(&plan, &kinds, Some(&record.to_json())).into_iter().map(|r| r.at(at.clone())));
    }

    if inv.json {
        out!("{}", serde_json::to_string_pretty(&plan.to_json())?);
    } else {
        out_raw!("{}", text(&plan));
    }
    if plan.refusals.is_empty() {
        return Ok(0);
    }
    let root = format!("{}/", checked.root.as_str().trim_end_matches('/'));
    let mut refused = Diagnostics::new();
    refused.borrow_sources_from(&checked.diags);
    for r in &plan.refusals {
        refused.push(r.to_diagnostic(&root));
    }
    refused.sort();
    eprint!("{}", refused.render());
    eprintln!("{} problem(s) refuse the walk of {}.", refused.error_count(), inv.path);
    Ok(1)
}
