//! `pact check --lock <catalogue | deployment folder>`: check, then write
//! each deployment's revision lock (`deployments/<d>/lock.yaml`) when no
//! error lies in what it reads (docs/102 §8.6, plan §4.2).
//!
//! What a lock holds and when one is stale is `pact_loader::serving::lock`;
//! this file only writes it, and holds the two parts of staleness a check of
//! the catalogue cannot see: the deployment as its author wrote it, and the
//! compiler that will read it.
//!
//! `--target <t>` says which render targets the revision is for: the records of
//! the others are then no part of it, and editing one changes nothing here.
//!
//! A deployment's own lock being stale or changed by hand is not an error in
//! what it reads: re-locking is the fix those refusals name, so it never
//! stands in the way of `pact check --lock`. A `lock:` written inside
//! `deployment.yaml` does: it must be taken out first, or the lock written
//! beside it would be one of two.

use anyhow::Result;
use camino::Utf8Path;
use pact_diag::{Diagnostic, Diagnostics, Severity};
use pact_loader::serving::lock::{BY_HAND, FILE, STALE, compute, compute_on, covered, covers, is_the_lock_file, print, read, stale, stale_diagnostic, stale_span};
use pact_loader::serving::{Checked, Merged};

use super::{Place, deployments_of, input_files, lies_in, load, merged_of, no_such_target};

/// Whether `d` is the deployment's own lock found stale or changed by hand,
/// in its own `lock.yaml`: what writing the lock again mends.
fn mended_by_locking(d: &Diagnostic, merged: &Merged) -> bool {
    (d.rule == STALE || d.rule == BY_HAND) && is_the_lock_file(d.span.file.as_str(), &merged.name)
}

/// Write the locks of every deployment `place` covers, for the render targets
/// `targets`; with none named, for those its lock already covers, or every one
/// the catalogue has. Nothing is written
/// for a deployment with an error in what it reads (or for a name the
/// catalogue has no deployment of); exit 1 then, after the others are
/// written.
pub fn write_locks(path: &Utf8Path, place: &Place, spec_text: &str, builtin_models: &str, targets: &[String]) -> Result<i32> {
    let checked = load(&place.root, spec_text, builtin_models)?;
    let cat = checked.catalogue();
    let compiler = pact_render::compiler_id();
    let mut refused = Diagnostics::new();
    refused.borrow_sources_from(&checked.diags);
    for t in targets.iter().filter(|t| cat.records("render-targets", t).is_none()) {
        refused.push(no_such_target(&cat, &checked.root, t));
    }
    if refused.has_errors() {
        eprint!("{}", refused.render());
        return Ok(2);
    }
    for name in deployments_of(&checked, place) {
        let Some(merged) = merged_of(&checked, &name) else {
            refused.push(Diagnostic::error(
                "cli/no-such-deployment",
                pact_diag::Span::whole_file(checked.root.join("deployments").join(&name)),
                format!("The catalogue at '{}' has no deployment called '{name}', so there is nothing to lock.", checked.root),
                format!("Name a folder under `{}/deployments/` that holds a `deployment.yaml`.", checked.root),
            ));
            continue;
        };
        let files = input_files(&checked, &merged);
        let errors: Vec<_> = checked
            .diags
            .items()
            .iter()
            .filter(|d| d.severity == Severity::Error && lies_in(d, &files) && !mended_by_locking(d, &merged))
            .cloned()
            .collect();
        if !errors.is_empty() {
            refused.extend(errors);
            continue;
        }
        let on = if targets.is_empty() { covers(&cat, &merged) } else { targets.iter().cloned().collect() };
        let lock = compute_on(&cat, &checked.authored, &merged, &compiler, &on);
        let text = print(&lock);
        let file = place.root.join("deployments").join(&name).join(FILE);
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&file, text)?;
        }
        let on: Vec<String> = covered(&lock).into_iter().collect();
        out!("locked deployments/{name} ({}){}", lock.digest, if on.is_empty() { String::new() } else { format!(" for {}", on.join(", ")) });
    }
    if refused.has_errors() {
        refused.sort();
        eprint!("{}", refused.render());
        eprintln!("{} problem(s): nothing was locked for the deployments they lie in ({path}).", refused.error_count());
        return Ok(1);
    }
    Ok(0)
}

/// `serving/a-stale-lock` for a locked deployment whose own text or whose
/// compiler moved since it was locked: the two parts of a lock a check of the
/// catalogue cannot see (its inputs and its version are held by
/// `pact_loader::serving::lock::check`). A lock written anywhere but its own
/// `lock.yaml` is refused there as written by hand, and nothing more is said
/// of it.
pub fn stale_revisions(checked: &Checked) -> Vec<Diagnostic> {
    let cat = checked.catalogue();
    let compiler = pact_render::compiler_id();
    let mut out = Vec::new();
    for merged in pact_loader::serving::resolve::merged(&cat).into_iter().filter(|m| !m.is_fixture) {
        let Some(entry) = merged.node.as_map().and_then(|m| m.get("lock")) else {
            continue;
        };
        if !is_the_lock_file(entry.key_span.file.as_str(), &merged.name) {
            continue;
        }
        let Some(written) = read(&merged.node) else {
            continue;
        };
        let now = compute(&cat, &checked.authored, &merged, &compiler);
        for s in stale(&written, &now).iter().filter(|s| s.what == "deployment" || s.what == "compiler") {
            let span = stale_span(&entry.node, s).unwrap_or_else(|| entry.key_span.clone());
            out.push(stale_diagnostic(&merged.name, span, s));
        }
    }
    out
}
