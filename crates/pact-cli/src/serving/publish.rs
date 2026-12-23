//! `pact publish <DEPLOYMENT> [--json]`
//!
//! The catalogue rows a deployment's measurements publish (docs/101 §5.2),
//! each figure naming its harness and sample size, with the cost to serve
//! beside the price.
//!
//! Owner: slice S4 (phases 3-4). Input and output only: what it decides is
//! `pact_control::figures`'. The deployment is compiled first, as `pact
//! compile` does: a problem in its inputs, or a stale lock, refuses it.
//! Without `--json` it prints the rows as a patch for the host's
//! `catalog.yaml` and the cost to serve as a report; with `--json`, one
//! document `{deployment, revision, rows}`. Exit 1 when a figure is
//! refused (a measurement that does not say how it was measured): the
//! refusal is on stderr, and nothing of that measurement is published. A
//! measurement record the checker refuses (a sample size below the floor, a
//! statistic that is not one) is an input: it refuses publishing, exit 1.

use anyhow::Result;
use pact_diag::{Diagnostic, Diagnostics};
use serde_json::json;

use super::{Invocation, compile_one, load, place_of};

/// Run `pact publish`. Exit 0 done, 1 refused or problems found (diagnostics on
/// stderr), 2 the command was misused; with `--json`, one JSON document on
/// stdout and nothing else.
pub fn run(inv: &Invocation) -> Result<i32> {
    let Some(place) = place_of(inv.path).filter(|p| p.deployment.is_some()) else {
        let mut said = Diagnostics::new();
        said.push(Diagnostic::error(
            "cli/not-a-deployment",
            pact_diag::Span::whole_file(inv.path.to_path_buf()),
            format!("'{}' is not a deployment's folder in a host's catalogue.", inv.path),
            "Name one deployment: `pact publish <catalogue>/deployments/<name>`.",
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
            eprintln!("{} problem(s) refuse publishing {}.", ds.error_count(), inv.path);
            return Ok(1);
        }
    };
    // The measurement it publishes from is an input of what it publishes: a
    // record the checker refuses publishes nothing. (One that does not say
    // how it was measured is refused below, beside the row it leaves bare.)
    let measurement = checked.root.join("measurements").join(format!("{name}.yaml"));
    let wrong: Vec<&Diagnostic> = checked
        .diags
        .items()
        .iter()
        .filter(|d| d.severity == pact_diag::Severity::Error && d.rule != pact_control::figures::UNMEASURED)
        .filter(|d| super::lies_in(d, &[measurement.to_string()]))
        .collect();
    if !wrong.is_empty() {
        let mut said = Diagnostics::new();
        said.borrow_sources_from(&checked.diags);
        for d in wrong {
            said.push(d.clone());
        }
        eprint!("{}", said.render());
        eprintln!("{} problem(s) in {measurement} refuse publishing {}: nothing of it is published.", said.error_count(), inv.path);
        return Ok(1);
    }
    let cat = checked.catalogue();
    let rows = pact_control::figures::publish::publish(&cat, &compiled.resolved);
    let mut refused = Diagnostics::new();
    let root = format!("{}/", place.root.as_str().trim_end_matches('/'));
    let mut seen = std::collections::BTreeSet::new();
    for r in rows.iter().flat_map(|r| r.refusals.iter()) {
        if seen.insert((r.rule, r.fact.clone())) {
            refused.push(r.to_diagnostic(&root));
        }
    }
    if inv.json {
        let doc = json!({
            "deployment": name,
            "revision": compiled.lock.short(),
            "rows": rows.iter().map(pact_control::figures::PublishedRow::to_json).collect::<Vec<_>>(),
        });
        out!("{}", serde_json::to_string_pretty(&doc)?);
    } else {
        out_raw!("{}", pact_control::figures::patch::row_patch_yaml(&name, &rows));
        out_raw!("{}", pact_control::figures::patch::cost_report_text(&rows));
    }
    if refused.has_errors() {
        refused.sort();
        eprint!("{}", refused.render());
        eprintln!("{} figure(s) refused: nothing of them is published.", refused.error_count());
        return Ok(1);
    }
    Ok(0)
}
