//! The commands that compile and render a host's deployments (plan §7):
//! `pact compile`, `pact render`, `pact check --lock`, and `pact check` of one
//! deployment's folder.
//!
//! Input and output only: loading is `pact_loader::serving::checked`, the
//! resolved deployment and the lock are `pact_loader::serving::{resolved,
//! lock}`, and rendering is `pact_render`. Nothing here names a target, an
//! engine or a vendor: a target is a record's name, and its renderer is found
//! by the record's `renderer:`.

pub mod bundle;
pub mod compile;
pub mod demand;
pub mod ir;
pub mod lock;
pub mod observe;
pub mod plan;
pub mod plan_change;
pub mod propose;
pub mod publish;
pub mod render;
pub mod walk;

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use camino::{Utf8Path, Utf8PathBuf};
use pact_diag::{Diagnostic, Diagnostics};
use pact_loader::serving::lock::{Lock, compute, compute_on, covered, read, stale, stale_diagnostic};
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Checked, Merged, resolve};

/// What every phase-3/4 command is given (plan §3.7): the path it was
/// pointed at, the whole command line (each command reads its own options
/// from it), the specification and the built-in model catalogue, and whether
/// it prints one JSON document (`--json`).
// Read by the slices' commands; the foundation's stubs read none of it yet.
#[allow(dead_code)]
pub struct Invocation<'a> {
    pub path: &'a Utf8Path,
    pub args: &'a [String],
    pub spec_text: &'a str,
    pub builtin_models: &'a str,
    pub unsafe_spec: bool,
    pub json: bool,
}

#[allow(dead_code)]
impl Invocation<'_> {
    /// The value after `flag`, the first time it is given.
    pub fn value_of(&self, flag: &str) -> Option<&str> {
        self.args.iter().position(|a| a == flag).and_then(|i| self.args.get(i + 1)).map(String::as_str)
    }

    /// Every value given after `flag`, in order (`--target a --target b`).
    pub fn values_of(&self, flag: &str) -> Vec<String> {
        self.args
            .iter()
            .enumerate()
            .filter(|(_, a)| *a == flag)
            .filter_map(|(i, _)| self.args.get(i + 1).cloned())
            .collect()
    }

    /// Whether `flag` was given.
    pub fn has(&self, flag: &str) -> bool {
        self.args.iter().any(|a| a == flag)
    }
}

/// The files that make a folder a host's catalogue.
const CATALOGUE_FILES: [&str; 2] = ["catalog.yaml", "catalog.yml"];

fn holds_catalogue(dir: &Utf8Path) -> bool {
    CATALOGUE_FILES.iter().any(|f| dir.join(f).is_file())
}

/// Where a path lies in a host's catalogue: the catalogue's folder, and the
/// deployment it names when it is one deployment's folder (or that folder's
/// `deployment.yaml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub root: Utf8PathBuf,
    pub deployment: Option<String>,
}

/// The deployment folder `path` is, inside a catalogue: `<root>/deployments/<d>`.
pub fn deployment_folder(path: &Utf8Path) -> Option<Place> {
    let folder = if path.is_file() { path.parent()? } else { path };
    let resolved;
    let folder = if folder.parent().and_then(Utf8Path::parent).is_some() {
        folder
    } else {
        resolved = folder.canonicalize_utf8().ok()?;
        resolved.as_path()
    };
    let name = folder.file_name()?;
    let deployments = folder.parent()?;
    if deployments.file_name() != Some("deployments") {
        return None;
    }
    let root = deployments.parent()?;
    let root = if root.as_str().is_empty() { Utf8Path::new(".") } else { root };
    holds_catalogue(root).then(|| Place {
        root: root.to_path_buf(),
        deployment: Some(name.to_string()),
    })
}

/// The catalogue `path` is, or the one whose deployment folder it is.
pub fn place_of(path: &Utf8Path) -> Option<Place> {
    if let Some(p) = deployment_folder(path) {
        return Some(p);
    }
    let folder = if path.is_file() { path.parent().filter(|p| !p.as_str().is_empty()).unwrap_or(Utf8Path::new(".")) } else { path };
    holds_catalogue(folder).then(|| Place {
        root: folder.to_path_buf(),
        deployment: None,
    })
}

/// The catalogue at `root`, loaded and checked against the specification
/// `spec_text`, whose own problems refuse the run.
/// The name a workspace declares (`name:`): what a binding names it by and
/// what the IR's L0 and L1 ids are made from — never the folder it was
/// checked out into. `None` when it declares none.
pub fn workspace_name(ws: &pact_doc::Node) -> Option<String> {
    ws.get("name").and_then(pact_loader::serving::text_of).map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

/// The refusal of a workspace that declares no `name:`.
pub fn unnamed_workspace(path: &str) -> Diagnostic {
    Diagnostic::error(
        "cli/a-workspace-with-no-name",
        pact_diag::Span::whole_file(path),
        format!("The workspace at '{path}' declares no `name:`, and the IR names its agents by the workspace's name."),
        "Write the workspace's `name:` — the name its binding names it by.".to_string(),
    )
}

pub fn load(root: &Utf8Path, spec_text: &str, builtin_models: &str) -> Result<Checked> {
    let mut sd = Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(spec_text, &mut sd);
    if sd.has_errors() {
        eprint!("{}", sd.render());
        bail!("cannot check against a broken specification");
    }
    Ok(pact_loader::serving::checked(root, &schema, builtin_models))
}

/// The deployments `place` covers, by name, sorted: the one it names, or
/// every deployment of the catalogue.
pub fn deployments_of(checked: &Checked, place: &Place) -> Vec<String> {
    match &place.deployment {
        Some(d) => vec![d.clone()],
        None => {
            let mut all: Vec<String> = checked.catalogue().deployments().map(|m| m.keys().cloned().collect()).unwrap_or_default();
            all.sort();
            all
        }
    }
}

/// The merged deployment `name`.
pub fn merged_of(checked: &Checked, name: &str) -> Option<Merged> {
    resolve::merged(&checked.catalogue()).into_iter().find(|m| !m.is_fixture && m.name == name)
}

/// The files a deployment's revision reads, as prefixes of the files the
/// loader names: its own folder, and every input of its lock that is a file
/// of the catalogue. A package's fixtures are not its inputs.
pub fn input_files(checked: &Checked, merged: &Merged) -> Vec<String> {
    let root = checked.root.as_str().trim_end_matches('/');
    let at = |rel: &str| if root.is_empty() || root == "." { rel.to_string() } else { format!("{root}/{rel}") };
    let mut out = vec![at(&format!("deployments/{}/", merged.name))];
    for key in pact_loader::serving::lock::inputs(&checked.catalogue(), merged).keys() {
        if key.starts_with("spec/") {
            continue;
        }
        if key.starts_with("catalog.yaml#") {
            out.push(at("catalog.yaml"));
        } else if key.starts_with("clusters/") || key.starts_with("packages/") {
            out.push(at(&format!("{key}/")));
        } else {
            out.push(at(&format!("{key}.yaml")));
            out.push(at(&format!("{key}/")));
        }
    }
    out.sort();
    out.dedup();
    out
}

fn normal(file: &str) -> &str {
    file.strip_prefix("./").unwrap_or(file)
}

/// Whether diagnostic `d` lies in one of `files` (and not in a package's
/// fixtures, which no deployment reads).
pub fn lies_in(d: &Diagnostic, files: &[String]) -> bool {
    let file = normal(d.span.file.as_str());
    if file.contains("/fixtures/") {
        return false;
    }
    files.iter().any(|f| {
        let f = normal(f);
        file == f.trim_end_matches('/') || (f.ends_with('/') && file.starts_with(f)) || file == f
    })
}

/// A deployment that compiled: its resolved form and the lock it is
/// labelled with (its own when locked; otherwise the lock it would be given).
pub struct Compiled {
    pub resolved: ResolvedDeployment,
    pub lock: Lock,
}

/// Compile deployment `name`: refused (with the diagnostics why) when an
/// error lies in its inputs or its lock is stale.
pub fn compile_one(checked: &Checked, name: &str) -> std::result::Result<Compiled, Diagnostics> {
    let mut said = Diagnostics::new();
    said.borrow_sources_from(&checked.diags);
    let Some(merged) = merged_of(checked, name) else {
        said.push(Diagnostic::error(
            "cli/no-such-deployment",
            pact_diag::Span::whole_file(checked.root.join("deployments").join(name)),
            format!("The catalogue at '{}' has no deployment called '{name}'.", checked.root),
            format!("Name a folder under `{}/deployments/`.", checked.root),
        ));
        return Err(said);
    };
    let files = input_files(checked, &merged);
    for d in checked.diags.items() {
        if d.severity == pact_diag::Severity::Error && lies_in(d, &files) {
            said.push(d.clone());
        }
    }
    // A lock that is there and is no file — a folder, a link — would be read
    // as no lock, or as an empty one: refused for what it is.
    let lock_file = checked.root.join("deployments").join(name).join(pact_loader::serving::lock::FILE);
    if let Ok(meta) = std::fs::symlink_metadata(&lock_file)
        && !meta.file_type().is_file()
    {
        let what = if meta.file_type().is_dir() { "a folder" } else if meta.file_type().is_symlink() { "a link" } else { "no ordinary file" };
        // What the loader made of it says nothing more.
        let file = lock_file.to_string();
        said.retain(|d| normal(d.span.file.as_str()) != normal(&file));
        said.push(Diagnostic::error(
            "serving/a-lock-written-by-hand",
            pact_diag::Span::whole_file(lock_file.clone()),
            format!(
                "'{lock_file}' is {what}, and a deployment's lock is the file `pact check --lock` writes there: read as it stands, it would be taken for no lock, or an empty one."
            ),
            format!("Remove '{lock_file}' and run `pact check --lock` to write the lock again."),
        ));
    }
    if said.has_errors() {
        said.sort();
        return Err(said);
    }
    let cat = checked.catalogue();
    let now = compute(&cat, &checked.authored, &merged, &pact_render::compiler_id());
    let written = read(&merged.node);
    if let Some(w) = &written {
        let span = pact_loader::serving::span_of(&merged.node, "lock").unwrap_or_else(|| merged.node.span.clone());
        for s in stale(w, &now) {
            said.push(stale_diagnostic(name, span.clone(), &s));
        }
        if said.has_errors() {
            said.sort();
            return Err(said);
        }
    }
    match pact_loader::serving::resolved::resolve(&cat, &merged, written.as_ref()) {
        Ok(resolved) => Ok(Compiled {
            resolved,
            lock: written.unwrap_or(now),
        }),
        Err(ds) => {
            said.extend(ds);
            Err(said)
        }
    }
}

/// The refusal of a render target the catalogue at `root` has no record of.
pub fn no_such_target(cat: &pact_loader::serving::Catalogue, root: &Utf8Path, target: &str) -> Diagnostic {
    let mut have: Vec<String> = cat.subject("render-targets").map(|m| m.keys().cloned().collect()).unwrap_or_default();
    have.sort();
    Diagnostic::error(
        "cli/no-such-target",
        pact_diag::Span::new("the command line", 1, 1, 0, 0),
        format!("The catalogue at '{root}' has no render target called '{target}'."),
        if have.is_empty() {
            format!("Add `records/render-targets/{target}.yaml` to the catalogue.")
        } else {
            format!("Name one of its render targets: {}.", have.join(", "))
        },
    )
}

/// `compiled` as the revision rendered on `targets`. A deployment with no
/// lock is given the lock those targets alone would give it, so the record of
/// a target nobody renders on labels nothing. A locked one is the revision
/// its lock says it is, and is refused on a target the lock does not cover.
pub fn on_targets(checked: &Checked, name: &str, mut compiled: Compiled, targets: &[String]) -> std::result::Result<Compiled, Diagnostics> {
    if targets.is_empty() {
        return Ok(compiled);
    }
    let asked: BTreeSet<String> = targets.iter().cloned().collect();
    if !compiled.resolved.revision.locked {
        if let Some(merged) = merged_of(checked, name) {
            compiled.lock = compute_on(&checked.catalogue(), &checked.authored, &merged, &pact_render::compiler_id(), &asked);
        }
        return Ok(compiled);
    }
    let has = covered(&compiled.lock);
    let outside: Vec<&str> = asked.difference(&has).map(String::as_str).collect();
    if outside.is_empty() {
        return Ok(compiled);
    }
    let quoted = |names: &[&str]| names.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ");
    let has: Vec<&str> = has.iter().map(String::as_str).collect();
    let all: BTreeSet<&str> = has.iter().chain(outside.iter()).copied().collect();
    let mut said = Diagnostics::new();
    said.push(Diagnostic::error(
        "cli/a-target-outside-the-lock",
        pact_diag::Span::whole_file(checked.root.join("deployments").join(name).join(pact_loader::serving::lock::FILE)),
        format!(
            "Deployment '{name}' is locked for {}, and not for {}: the revision does not say which record it would be rendered by there.",
            if has.is_empty() { "no render target".to_string() } else { quoted(&has) },
            quoted(&outside)
        ),
        format!(
            "Run `pact check --lock deployments/{name} {}` to make a revision that covers it.",
            all.iter().map(|t| format!("--target {t}")).collect::<Vec<_>>().join(" ")
        ),
    ));
    Err(said)
}

/// `pact check <deployment folder>`: the enclosing catalogue is checked, and
/// only what is wrong in the deployment's folder and its inputs is printed.
pub fn check_deployment(path: &Utf8Path, place: &Place, spec_text: &str, builtin_models: &str, quiet: bool, deny_warnings: bool) -> Result<i32> {
    let checked = load(&place.root, spec_text, builtin_models)?;
    // The deployment-text and compiler parts of a stale lock, which `load`
    // alone cannot see (as `pact check <catalogue>` appends them).
    let revisions = lock::stale_revisions(&checked);
    let name = place.deployment.clone().unwrap_or_default();
    let mut mine = Diagnostics::new();
    mine.borrow_sources_from(&checked.diags);
    match merged_of(&checked, &name) {
        Some(merged) => {
            let files = input_files(&checked, &merged);
            for d in checked.diags.items().iter().chain(revisions.iter()).filter(|d| lies_in(d, &files)) {
                mine.push(d.clone());
            }
        }
        None => {
            for d in checked.diags.items().iter().chain(revisions.iter()) {
                mine.push(d.clone());
            }
        }
    }
    mine.sort();
    if !mine.is_empty() {
        out_raw!("{}", mine.render());
    }
    let (errors, warnings) = (mine.error_count(), mine.warning_count());
    if !quiet {
        match (errors, warnings) {
            (0, 0) => out!("OK — {path} loaded cleanly, checked inside {} with the files it reads.", place.root),
            (0, w) => out!("OK — {path} loaded with {w} warning(s)."),
            (e, 0) => out!("{e} problem(s) found in {path}. Nothing was run."),
            (e, w) => out!("{e} problem(s) and {w} warning(s) found in {path}."),
        }
    }
    Ok(if errors > 0 || (deny_warnings && warnings > 0) { 1 } else { 0 })
}
