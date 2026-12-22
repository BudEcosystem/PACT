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
//! refusal as a diagnostic on stderr. A hop that forks or joins (phase 5)
//! has lines of its own under it, and each mirror (phase 6) a line; a plan
//! with neither prints as before. With `--json`: the plan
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

/// The lines under a hop that starts several requests at once (phase 5):
/// its width and warm-up, each `let`, the stop rule, and what each attempt
/// reports. Printed only for such a hop, so a route without one prints as
/// before.
fn fork_text(f: &walker::ForkPlan) -> String {
    let mut out = format!(
        "  fork: {} started {} at once, warm-up {}{}\n",
        f.work,
        f.width.text(),
        f.warmup.text(),
        f.shares.as_deref().map(|s| format!(", sharing {s}")).unwrap_or_default()
    );
    for l in &f.lets {
        out.push_str(&format!(
            "  let {} = the answer of {} on {} ({}), by the stage contract; value from {}\n",
            l.name,
            l.work,
            if l.pools.is_empty() { "no pool".to_string() } else { l.pools.join(", ") },
            l.when,
            l.value_from
        ));
    }
    if let Some(c) = &f.cancel {
        out.push_str(&format!(
            "  stop: {}{} set to {} on {}\n",
            c.setting,
            c.pointer.as_deref().map(|p| format!(" ({p})")).unwrap_or_default(),
            c.value.text(),
            c.on
        ));
    }
    out.push_str(&format!("  per attempt: {}\n", f.per_attempt.join(", ")));
    out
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
        if let Some(f) = &h.fork {
            out.push_str(&fork_text(f));
        }
        if let Some(j) = &h.join {
            out.push_str(&format!(
                "  join: until {}{}\n",
                j.until,
                j.decided_from.as_deref().map(|p| format!(", decided by {p}")).unwrap_or_default()
            ));
        }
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
    for m in &plan.mirrors {
        out.push_str(&format!("mirror {}: a share {} of its calls copied to {}, answers never returned\n", m.class, m.share, m.to));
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
    walker::fork::name_settings(&mut plan, &cat, rd);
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
