//! `pact bundle <DEPLOYMENT> --from <FOLDER> --to <FOLDER>   |   pact bundle <BUNDLE> --verify`
//!
//! The air-gap bundle of a locked revision (docs/102 §6.7, D17; §15 test 33):
//! every artefact the revision needs, by kind, name and digest
//! (`pact_control::bundle::manifest`), copied from a folder the user names
//! and verified on read. **Nothing is fetched**: an artefact the folder does
//! not hold is refused by name.
//!
//! - **Build.** `--from` holds files named `sha256-<hex>`. Each artefact is
//!   first verified there; only when every one verifies is each copied to
//!   `<to>/artefacts/sha256-<hex>`, the manifest written to
//!   `<to>/manifest.json` (holding the lock digest), and the bundle read back
//!   from `<to>` and verified again. A deployment that is not locked is
//!   refused ("lock it first").
//! - **Verify.** `<BUNDLE>/manifest.json` is read strictly (a manifest that
//!   cannot be a whole bundle — no deployment, a lock that is no digest, no
//!   artefact, no image or weights — is refused) and every artefact re-read
//!   from `<BUNDLE>` and hashed. With `--against <DEPLOYMENT>`, the manifest
//!   the deployment's lock gives is built again and every artefact of it must
//!   be in the bundle, at that lock: the manifest itself is not trusted to
//!   say what the bundle should hold.
//!
//! Exit 0 done; 1 refused (diagnostics on stderr; nothing written when a
//! build is refused before copying); 2 the command was misused. With
//! `--json`, one JSON document on stdout: `{manifest, verified, refusals}`.
//!
//! Owner: slice S5 (phases 3-4). Input and output only: what it decides is
//! `pact_control::bundle`'s.

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use pact_control::Refusal;
use pact_control::bundle::check::{MANIFEST_FILE, against, digest_of, read_manifest};
use pact_control::bundle::manifest::{ARTEFACTS, hex_of};
use pact_control::bundle::{Manifest, manifest, verify};
use pact_diag::{Diagnostic, Diagnostics, Span};
use serde_json::{Value, json};

use super::{Invocation, compile_one, deployment_folder, load};

fn misused(rule: &'static str, message: String, fix: String) -> i32 {
    let mut said = Diagnostics::new();
    said.push(Diagnostic::error(rule, Span::new("the command line", 1, 1, 0, 0), message, fix));
    eprint!("{}", said.render());
    2
}

/// The name a bundle's `from` gives an artefact's file, when it is the one
/// form a bundle writes (`artefacts/sha256-<hex>`): nothing else is read, so
/// a manifest can never send a read outside its folder.
fn artefact_file(from: &str) -> Option<&str> {
    let file = from.strip_prefix(ARTEFACTS)?.strip_prefix('/')?;
    let hex = file.strip_prefix("sha256-")?;
    hex_of(&format!("sha256:{hex}")).map(|_| file)
}

/// A reader of a folder that holds artefacts by file name (`--from`), or of
/// a bundle's `artefacts/` (`--to`, `<BUNDLE>`): what `verify` reads with.
pub(super) fn reader(dir: Utf8PathBuf) -> impl Fn(&str) -> std::io::Result<Option<String>> {
    move |from: &str| artefact_file(from).map_or(Ok(None), |f| digest_of(dir.join(f).as_std_path()))
}

fn report(json: bool, manifest: Option<&Manifest>, refusals: &[Refusal], root: &str) -> Result<()> {
    if json {
        let doc = json!({
            "manifest": manifest.map_or(Value::Null, Manifest::to_json),
            "verified": manifest.is_some() && refusals.is_empty(),
            "refusals": pact_control::change::refusals_json(refusals),
        });
        out!("{}", serde_json::to_string_pretty(&doc)?);
    }
    if !refusals.is_empty() {
        let mut said = Diagnostics::new();
        for r in refusals {
            said.push(r.to_diagnostic(root));
        }
        eprint!("{}", said.render());
    }
    Ok(())
}

/// Run `pact bundle`.
pub fn run(inv: &Invocation) -> Result<i32> {
    if inv.has("--verify") {
        return verify_bundle(inv);
    }
    let (Some(from), Some(to)) = (inv.value_of("--from"), inv.value_of("--to")) else {
        return Ok(misused(
            "cli/bundle-needs-from-and-to",
            "`pact bundle` builds a bundle from a folder into another, and was not given both.".to_string(),
            "Write `pact bundle <deployment folder> --from <folder of sha256-<hex> files> --to <folder>`, or `pact bundle <bundle> --verify`.".to_string(),
        ));
    };
    let Some(place) = deployment_folder(inv.path) else {
        return Ok(misused(
            "cli/not-a-deployment",
            format!("'{}' is not a deployment's folder inside a catalogue.", inv.path),
            "Name one deployment's folder: `pact bundle <catalogue>/deployments/<name> --from <folder> --to <folder>`.".to_string(),
        ));
    };
    let (from, to) = (Utf8PathBuf::from(from), Utf8PathBuf::from(to));
    if !from.is_dir() {
        return Ok(misused(
            "cli/bundle-needs-from-and-to",
            format!("'{from}' is not a folder to copy artefacts from."),
            "Name the folder that holds the artefacts, each in a file named `sha256-<hex>` after its digest.".to_string(),
        ));
    }
    let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
    let name = place.deployment.clone().unwrap_or_default();
    let compiled = match compile_one(&checked, &name) {
        Ok(c) => c,
        Err(ds) => {
            eprint!("{}", ds.render());
            eprintln!("{} problem(s) refuse bundling {}.", ds.error_count(), inv.path);
            return Ok(1);
        }
    };
    let root = format!("{}/", place.root);
    let root = root.as_str();
    let m = match manifest(&checked.catalogue(), &compiled.resolved, &compiled.lock) {
        Ok(m) => m,
        Err(refusals) => {
            report(inv.json, None, &refusals, root)?;
            return Ok(1);
        }
    };

    // Every artefact verified where it is read from, before anything is
    // written.
    let at_source = verify(&m, &reader(from.clone()));
    if !at_source.is_empty() {
        // Said where the file was looked for: `--from` holds them by name.
        let refusals: Vec<Refusal> = at_source
            .into_iter()
            .map(|r| {
                let file = r.at.as_deref().and_then(artefact_file).map(str::to_string).unwrap_or_default();
                r.at(from.join(file).to_string())
            })
            .collect();
        report(inv.json, Some(&m), &refusals, "")?;
        return Ok(1);
    }
    let into = to.join(ARTEFACTS);
    std::fs::create_dir_all(&into)?;
    for a in &m.artefacts {
        if let Some(file) = artefact_file(&a.from) {
            std::fs::copy(from.join(file), into.join(file))?;
        }
    }
    let text = serde_json::to_string_pretty(&m.to_json())? + "\n";
    std::fs::write(to.join(MANIFEST_FILE), text)?;

    // Read back from where it was written, as an air-gapped site would.
    let (written, refusals) = read_back(&to);
    report(inv.json, written.as_ref(), &refusals, "")?;
    if !refusals.is_empty() {
        return Ok(1);
    }
    if !inv.json {
        out!(
            "Bundled {} artefact(s) of deployment '{}' at lock {} into {to}; every one verified on read.",
            m.artefacts.len(),
            m.deployment,
            m.lock
        );
    }
    Ok(0)
}

/// The bundle at `dir`: its manifest read strictly, and every way its
/// artefacts do not verify.
fn read_back(dir: &Utf8Path) -> (Option<Manifest>, Vec<Refusal>) {
    let text = std::fs::read_to_string(dir.join(MANIFEST_FILE)).unwrap_or_default();
    match read_manifest(&text) {
        Ok(m) => {
            let refusals = verify(&m, &reader(dir.join(ARTEFACTS)))
                .into_iter()
                .map(|r| {
                    let at = r.at.clone().unwrap_or_default();
                    r.at(dir.join(at).to_string())
                })
                .collect();
            (Some(m), refusals)
        }
        Err(r) => (None, vec![r.at(dir.join(MANIFEST_FILE).to_string())]),
    }
}

/// `pact bundle <BUNDLE> --verify`.
fn verify_bundle(inv: &Invocation) -> Result<i32> {
    if !inv.path.is_dir() {
        return Ok(misused(
            "cli/not-a-bundle",
            format!("'{}' is not a folder a bundle was written to.", inv.path),
            format!("Name the folder `pact bundle --to` wrote: it holds `{MANIFEST_FILE}` and `{ARTEFACTS}/`."),
        ));
    }
    let (m, mut refusals) = read_back(inv.path);
    if let Some(dep) = inv.value_of("--against") {
        let Some(place) = deployment_folder(Utf8Path::new(dep)) else {
            return Ok(misused(
                "cli/not-a-deployment",
                format!("'{dep}' is not a deployment's folder inside a catalogue."),
                "Name the deployment the bundle was built of: `pact bundle <bundle> --verify --against <catalogue>/deployments/<name>`.".to_string(),
            ));
        };
        let checked = load(&place.root, inv.spec_text, inv.builtin_models)?;
        let name = place.deployment.clone().unwrap_or_default();
        let compiled = match compile_one(&checked, &name) {
            Ok(c) => c,
            Err(ds) => {
                eprint!("{}", ds.render());
                eprintln!("{} problem(s) refuse verifying against {dep}.", ds.error_count());
                return Ok(1);
            }
        };
        match manifest(&checked.catalogue(), &compiled.resolved, &compiled.lock) {
            Ok(wanted) => {
                if let Some(m) = &m {
                    refusals.extend(against(m, &wanted).into_iter().map(|r| {
                        let at = r.at.clone().unwrap_or_default();
                        r.at(inv.path.join(at).to_string())
                    }));
                }
            }
            Err(r) => refusals.extend(r),
        }
    }
    report(inv.json, m.as_ref(), &refusals, "")?;
    if !refusals.is_empty() {
        return Ok(1);
    }
    if !inv.json
        && let Some(m) = &m
    {
        out!(
            "The bundle at {} holds all {} artefact(s) of deployment '{}' at lock {}; every one verified on read.",
            inv.path,
            m.artefacts.len(),
            m.deployment,
            m.lock
        );
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading any path below `artefacts/` (no
    /// `sha256-<hex>` form check) fails this test.
    #[test]
    fn a_bundle_reads_only_artefacts_by_digest_inside_its_folder() {
        let hex = "a".repeat(64);
        assert_eq!(artefact_file(&format!("artefacts/sha256-{hex}")), Some(format!("sha256-{hex}").as_str()));
        assert_eq!(artefact_file("artefacts/../../etc/passwd"), None);
        assert_eq!(artefact_file(&format!("elsewhere/sha256-{hex}")), None);
    }
}
