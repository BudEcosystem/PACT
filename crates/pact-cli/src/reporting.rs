//! `--json`: what `check`, `show`, `waits` and `discover` found, as data
//! (`site-docs/reference/cli.md`, "Diagnostics as data").
//!
//! The rendered report is written for the D13 reader, and its sentences are
//! reworded whenever one reads badly. A host that sits between that reader and
//! PACT — a product that shows the problems in its own screens, blocks on an
//! error, and marks the agent each one is about — cannot parse sentences that
//! change. So the same diagnostics are printed as one JSON object, with the
//! stable rule id as a field of its own and every part the renderer prints:
//!
//! ```text
//! {"diagnostics": [{"severity", "rule", "message", "fix", "file", "line",
//!                   "column", "related": [...], "agent"}],
//!  "errors": 0, "warnings": 0, "notes": 1, "egress": {...} | null,
//!  "root": "/abs/path/of/the/folder/files/are/relative/to"}
//! ```
//!
//! Nothing else about a command changes: the same checks run, the same exit
//! code comes back, and `show`, `waits` and `discover` print the same document
//! on stdout. Only where the diagnostics go, and in what form, is different.

use camino::{Utf8Path, Utf8PathBuf};
use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;
use serde_json::{Value as J, json};

/// Whether `--json` was typed.
pub fn asked_for(args: &[String]) -> bool {
    args.iter().any(|a| a == "--json")
}

/// The folder a report's file names are relative to: the folder that was read.
///
/// The SAME folder the loader was given, spelt the way it was given, because
/// the spans it builds begin with exactly that spelling; a canonical form of it
/// would match no span when the path was typed relative.
pub fn folder_of(path: &Utf8Path) -> Utf8PathBuf {
    if path.is_dir() {
        path.to_owned()
    } else {
        path.parent().unwrap_or(path).to_owned()
    }
}

/// Which agent a diagnostic is about: the key under `agents:`, or `None`.
///
/// Read off the file first — anything under `agents/<key>/`, or the flat
/// `agents/<key>.yaml`, is that agent's — and then, for an agent written
/// inline (in `workspace.yaml` or a `.pact` file), off where its block sits in
/// the file. A diagnostic about a tool, a policy or a port is about no one
/// agent, even when only one agent uses it: who uses what is in the document,
/// and a host that wants it reads it there.
pub fn agent_of(root: &Utf8Path, document: Option<&Node>, d: &Diagnostic) -> Option<String> {
    let agents = document
        .and_then(|doc| doc.get("agents"))
        .and_then(Node::as_map);
    let known = |key: &str| {
        agents.map_or_else(
            || root.join("agents").join(key).exists(),
            |a| a.contains_key(key),
        )
    };
    let relative = d
        .span
        .file
        .strip_prefix(root)
        .ok()
        .map(Utf8Path::to_owned)
        .or_else(|| {
            let canonical = root.canonicalize_utf8().ok()?;
            d.span
                .file
                .strip_prefix(&canonical)
                .ok()
                .map(Utf8Path::to_owned)
        });
    if let Some(relative) = relative {
        let mut parts = relative.components();
        if parts.next().map(|c| c.as_str()) == Some("agents")
            && let Some(first) = parts.next()
        {
            let name = first.as_str();
            let key = [".yaml", ".yml", ".md"]
                .iter()
                .find_map(|ext| name.strip_suffix(ext))
                .unwrap_or(name);
            if known(key) {
                return Some(key.to_string());
            }
        }
    }
    agents?
        .iter()
        .find(|(_, e)| {
            let s = &e.node.span;
            s.file == d.span.file
                && s.byte_end > s.byte_start
                && (s.byte_start..s.byte_end).contains(&d.span.byte_start)
        })
        .map(|(key, _)| key.clone())
}

/// The workspace's egress boundary as data, said only where `pact check` would
/// say it in words: a workspace that loaded with no errors.
pub fn egress(document: Option<&Node>, is_a_workspace: bool, errors: usize) -> J {
    match document {
        Some(doc) if is_a_workspace && errors == 0 => crate::egress::Boundary::read(doc).to_json(),
        _ => J::Null,
    }
}

/// The one object `--json` prints.
pub fn object(diags: &Diagnostics, root: &Utf8Path, document: Option<&Node>, egress: J) -> J {
    let report = diags.report(Some(root), |d| agent_of(root, document, d));
    let mut out = serde_json::to_value(report).unwrap_or(J::Null);
    if let Some(map) = out.as_object_mut() {
        map.insert("egress".into(), egress);
        map.insert("root".into(), J::String(absolute(root).to_string()));
    }
    out
}

/// Several collections in one object — `discover`, which reads one workspace
/// after another under the folder it was given. Each diagnostic keeps the
/// agent of its own workspace, and every file is relative to `root`.
pub fn object_of_many(parts: &[(Diagnostics, Utf8PathBuf, Option<Node>)], root: &Utf8Path) -> J {
    let mut diagnostics = Vec::new();
    let (mut errors, mut warnings, mut notes) = (0, 0, 0);
    for (diags, workspace, document) in parts {
        let report = diags.report(Some(root), |d| agent_of(workspace, document.as_ref(), d));
        errors += report.errors;
        warnings += report.warnings;
        notes += report.notes;
        diagnostics.extend(report.diagnostics);
    }
    json!({
        "diagnostics": serde_json::to_value(diagnostics).unwrap_or(J::Null),
        "errors": errors,
        "warnings": warnings,
        "notes": notes,
        "egress": J::Null,
        "root": absolute(root).to_string(),
    })
}

/// A command that could not run at all — no tree was read — as the same object,
/// for `main` to print in place of a bare `error:` line.
pub fn could_not_run(message: &str) -> J {
    let mut diags = Diagnostics::new();
    diags.push(pact_diag::Diagnostic::error(
        "cli/nothing-was-read",
        pact_diag::Span::whole_file(crate::COMMAND_LINE),
        message.to_string(),
        "Check the path and the command, then run it again.",
    ));
    object(&diags, Utf8Path::new(""), None, J::Null)
}

/// Print `value` on stderr, the channel diagnostics always take beside a
/// document on stdout.
pub fn to_stderr(value: &J) {
    eprintln!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
    );
}

fn absolute(p: &Utf8Path) -> Utf8PathBuf {
    if p.as_str().is_empty() {
        return Utf8PathBuf::new();
    }
    crate::discover::absolutise(p).unwrap_or_else(|| p.to_owned())
}
