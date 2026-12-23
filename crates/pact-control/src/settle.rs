//! **What an observed state says of itself, held together** once every
//! `running[].file` has been read: a stored compile output is the revision it
//! is filed under, and a unit is one the deployment has.
//!
//! - [`mismatched`]: a `running` entry whose compile output is another
//!   deployment's, or says another `spec`, `lock` or label than the entry
//!   does, or was edited since it was printed (its own `digest`, when it is
//!   read from a file), is refused: every diff would be taken against the wrong revision.
//!   Output that says no `revision:` at all is refused when it was read from
//!   a file, and taken as it is when it was written inline (a hand-made
//!   state, whose entry is the only thing that names it).
//! - [`unit_ids`]: a target carries a unit's id as a label, the first twelve
//!   hex digits of its hash (`pact/unit`). The id is put back from the
//!   deployment and the pools it may be of, and only where the hash matches.
//! - [`undeclared`]: a unit whose id is no pool's, of the target or of any
//!   revision that runs, is refused by name: it would be counted for nothing.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Span};
use pact_loader::serving::resolved::{ObservedUnit, ids, json};
use pact_render::names::unit_label;

use crate::observed::{DOES_NOT_READ, Observed, StoredRevision};

fn refused(file: &str, what: String, fix: &str) -> Diagnostic {
    Diagnostic::error(DOES_NOT_READ, Span::whole_file(file), what, fix.to_string())
}

/// Why `r` is not the revision it is filed under, or `None`.
fn mismatch(r: &StoredRevision, deployment: &str) -> Option<String> {
    let of = |key: &str| r.compiled.get(key).and_then(serde_json::Value::as_str);
    if let Some(d) = of("deployment").filter(|d| *d != deployment) {
        return Some(format!("its compile output is of deployment '{d}'"));
    }
    if let Some(lock) = &r.lock {
        let short: String = lock.trim_start_matches("sha256:").chars().take(12).collect();
        if lock.starts_with("sha256:") && lock.len() == 71 && short != r.short {
            return Some(format!("its lock is {lock}, whose label is {short}"));
        }
    }
    let Some(revision) = r.compiled.get("revision") else {
        return (r.file.is_some() && r.compiled.is_object()).then(|| "its compile output says no `revision:`".to_string());
    };
    let says = |key: &str| revision.get(key).and_then(serde_json::Value::as_str);
    if let Some(spec) = says("spec").filter(|s| *s != r.spec) {
        return Some(format!("its `spec:` is {}, and its compile output is of {spec}", r.spec));
    }
    if let (Some(lock), Some(entry)) = (says("lock"), &r.lock)
        && lock != entry
    {
        return Some(format!("its `lock:` is {entry}, and its compile output was locked as {lock}"));
    }
    // What is written inline may have gone through another notation, which
    // keeps no number's spelling; a file is the compiler's own text.
    if r.file.is_some()
        && let Some(says) = of("digest")
    {
        let is = json::digest_of_printed(&r.compiled);
        if is != says {
            return Some(format!("its compile output says its digest is {says}, and what it holds has the digest {is}: it was edited"));
        }
    }
    None
}

/// Every running revision of `o` that is not what it is filed as.
pub fn mismatched(o: &Observed, file: &str) -> Vec<Diagnostic> {
    o.running
        .iter()
        .filter_map(|r| {
            let why = mismatch(r, &o.deployment)?;
            Some(refused(
                file,
                format!("The observed state in '{file}' files a compile output as running revision {} of '{}', and {why}.", r.short, o.deployment),
                "Put there what `pact compile` printed for that revision, with the `spec` and `lock` it says under `revision:`.",
            ))
        })
        .collect()
}

/// The pools of every running revision, by name.
fn running_pools(o: &Observed) -> BTreeSet<String> {
    o.running
        .iter()
        .flat_map(StoredRevision::pools)
        .filter_map(|p| Some(p.get("name")?.as_str()?.to_string()))
        .collect()
}

/// Every unit of `units` named by its label given its id again, looked for
/// among `pools` and the pool its own row names.
pub fn unit_ids(deployment: &str, units: &mut [ObservedUnit], pools: &BTreeSet<String>) {
    for u in units {
        let own = u.pool.iter().cloned();
        if let Some(pool) = pools.iter().cloned().chain(own).find(|p| unit_label(&ids::unit(deployment, p)) == u.unit) {
            u.unit = ids::unit(deployment, &pool);
            // The pool's own name, where its label is a spelling of it.
            u.pool = Some(pool);
        }
    }
}

/// [`unit_ids`] over an observed state: the pools `declared` and those of
/// every running revision.
pub fn name_units(o: &mut Observed, declared: &[String]) {
    let mut pools = running_pools(o);
    pools.extend(declared.iter().cloned());
    unit_ids(&o.deployment.clone(), &mut o.slice.units, &pools);
}

/// Every unit of `o` that is of no pool: neither one `declared` nor one of a
/// revision that runs.
pub fn undeclared(o: &Observed, declared: &[String], file: &str) -> Vec<Diagnostic> {
    let mut pools = running_pools(o);
    pools.extend(declared.iter().cloned());
    let known: BTreeSet<String> = pools.iter().map(|p| ids::unit(&o.deployment, p)).collect();
    let unknown: BTreeSet<&str> = o.slice.units.iter().map(|u| u.unit.as_str()).filter(|u| !known.contains(*u)).collect();
    unknown
        .into_iter()
        .map(|u| {
            refused(
                file,
                format!(
                    "The observed state in '{file}' reports unit '{u}', which is a unit of no pool of '{}', nor of any revision under `running:`.",
                    o.deployment
                ),
                "Leave out a unit that is another deployment's; for one of this deployment, add the compile output of the revision it runs under `running:`.",
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LOCK: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn state(compiled: serde_json::Value, file: Option<&str>) -> Observed {
        Observed {
            deployment: "d".into(),
            running: vec![StoredRevision {
                spec: "sha256:s".into(),
                lock: Some(LOCK.into()),
                short: "0123456789ab".into(),
                compiled,
                file: file.map(str::to_string),
            }],
            ..Observed::default()
        }
    }

    /// Mutation, measured: `mismatch` answering `None` fails every refusal
    /// below.
    #[test]
    fn a_compile_output_is_the_revision_it_is_filed_under() {
        let said = |c: serde_json::Value, f: Option<&str>| mismatched(&state(c, f), "o.yaml").len();
        assert_eq!(said(json!({"deployment": "d", "revision": {"spec": "sha256:s", "lock": LOCK}}), Some("r.json")), 0);
        assert_eq!(said(json!({"deployment": "d", "revision": {"spec": "sha256:s", "lock": null}}), None), 0);
        assert_eq!(said(json!({"deployment": "e", "revision": {"spec": "sha256:s"}}), None), 1, "another deployment's");
        assert_eq!(said(json!({"deployment": "d", "revision": {"spec": "sha256:t"}}), None), 1, "another spec");
        assert_eq!(said(json!({"deployment": "d", "revision": {"spec": "sha256:s", "lock": "sha256:u"}}), None), 1, "another lock");
        assert_eq!(said(json!({"deployment": "d"}), Some("r.json")), 1, "a file that says no revision");
        assert_eq!(said(json!({"fields": []}), None), 0, "inline, and nothing said");
        let mut o = state(json!({}), None);
        o.running[0].short = "ffffffffffff".into();
        assert_eq!(mismatched(&o, "o.yaml").len(), 1, "a label that is not its lock's");
    }

    /// Mutation, measured: matching a hash by the pool label alone (no hash
    /// compared) renames the last unit and fails.
    #[test]
    fn a_unit_label_is_put_back_only_where_its_hash_matches() {
        let unit = |label: String, pool: &str| ObservedUnit { unit: label, pool: Some(pool.into()), ..ObservedUnit::default() };
        let mut units = vec![unit(unit_label("d#pool/a/unit"), "a"), unit(unit_label("d#pool/gone/unit"), "gone"), unit("ffffffffffff".into(), "a")];
        unit_ids("d", &mut units, &BTreeSet::from(["a".to_string()]));
        let got: Vec<&str> = units.iter().map(|u| u.unit.as_str()).collect();
        assert_eq!(got, ["d#pool/a/unit", "d#pool/gone/unit", "ffffffffffff"]);
        let o = Observed { deployment: "d".into(), slice: pact_loader::serving::resolved::ObservedSlice { units, ..Default::default() }, ..Observed::default() };
        assert_eq!(undeclared(&o, &["a".into(), "gone".into()], "o.yaml").len(), 1);
    }
}
