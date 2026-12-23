//! **The bundle manifest** (docs/102 §6.7 "Air-gapped", D17; §15 test 33):
//! every artefact a locked revision needs, each by kind, name and digest,
//! read from the catalogue the lock was taken of. Nothing is fetched: the
//! manifest names files, and [`super::check::check`] reads them from a folder the
//! caller gives.
//!
//! | Kind | Where its digest is read |
//! |---|---|
//! | `image` | each pool's engine record, `image.digest` |
//! | `plugin` | each plugin installed into a pool's engine, `records/engine-plugins/<p>` `digest:` |
//! | `weights`, `compile-cache`, `tokenizer`, … | each artefact the lock lists as an input (`records/artefacts/<a>`, named by a pool setting), its `artefact:` and `digest:` |
//! | `eval-set` | each binding (`bindings/<b>`) of a workspace bound to the deployment — directly or through a fallback, the gate's own bound set ([`crate::gate::bound::bound`]): its suite's `digest:`, named by the workspace |
//! | `judge-model` | each judge such a binding names: the artefact of the judge's name, `records/artefacts/<model>` |
//! | `signature-root` | each artefact the site profile names under `signature-roots:` |
//!
//! Sorted by kind and name; one entry per kind and name.

use std::collections::BTreeSet;

use pact_doc::Node;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Catalogue, text_of, words};

use super::{Artefact, Manifest};
use crate::Refusal;

/// The rule a bundle of a revision that is not locked is refused under:
/// what a bundle holds is what the lock pinned, so there must be one.
pub const UNLOCKED: &str = "serving/a-bundle-of-an-unlocked-revision";

/// The rule an artefact whose record says no digest is refused under: it
/// could not be told from another file of its name.
pub const NO_DIGEST: &str = "serving/an-artefact-with-no-digest";

/// The rule an artefact the bundle does not hold is refused under.
pub const MISSING: &str = "serving/a-bundle-missing-an-artefact";

/// The rule an artefact whose bytes do not hash to its digest is refused
/// under.
pub const DOES_NOT_VERIFY: &str = "serving/an-artefact-that-does-not-verify";

/// The rule an artefact that is there and cannot be read is refused under.
pub const DOES_NOT_READ: &str = "serving/an-artefact-that-cannot-be-read";

/// The folder of a bundle its artefacts are copied into, and the source
/// folder's file name for one: `sha256-<hex>`.
pub const ARTEFACTS: &str = "artefacts";

/// The hex of a `sha256:` digest, when it is one: 64 lowercase hex digits.
pub fn hex_of(digest: &str) -> Option<&str> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))).then_some(hex)
}

/// The file an artefact of `digest` is named in a folder: `sha256-<hex>`.
pub fn file_name(digest: &str) -> Option<String> {
    hex_of(digest).map(|h| format!("sha256-{h}"))
}

/// What the manifest is built from, gathered with every refusal.
struct Gather {
    found: BTreeSet<Artefact>,
    refusals: Vec<Refusal>,
}

impl Gather {
    /// One artefact named `kind` `name`, whose digest is `digest`, written in
    /// `place` (the record and field an author fixes).
    fn add(&mut self, kind: &str, name: &str, digest: Option<String>, place: &str) {
        let Some(digest) = digest.filter(|d| !d.trim().is_empty()) else {
            self.refusals.push(
                Refusal::new(
                    NO_DIGEST,
                    format!("the {kind} '{name}' the revision needs names no digest in {place}"),
                    format!("`sha256:` and the digest of the {kind}'s file, so the bundle can hold exactly it"),
                    "nothing else tells this file from another of its name".to_string(),
                    format!("Write the {kind}'s `sha256:` digest in {place}, then lock the deployment again."),
                )
                .at(place.to_string()),
            );
            return;
        };
        match file_name(&digest) {
            Some(file) => {
                self.found.insert(Artefact {
                    kind: kind.to_string(),
                    name: name.to_string(),
                    digest,
                    from: format!("{ARTEFACTS}/{file}"),
                });
            }
            None => self.refusals.push(
                Refusal::new(
                    NO_DIGEST,
                    format!("the {kind} '{name}' names '{digest}' in {place}, which is not a digest"),
                    "`sha256:` and 64 lowercase hex digits".to_string(),
                    format!("'{digest}'"),
                    format!("Write the {kind}'s `sha256:` digest in {place}."),
                )
                .at(place.to_string()),
            ),
        }
    }
}

fn record_text(record: &Node, key: &str) -> Option<String> {
    record.get(key).and_then(text_of)
}

/// An artefact record of the catalogue, by name: its kind (`artefact:`,
/// else `wanted`) and digest.
fn artefact_record(cat: &Catalogue, g: &mut Gather, name: &str, wanted: &str) {
    let place = format!("records/artefacts/{name}.yaml");
    match cat.records("artefacts", name) {
        Some(record) => {
            let kind = record_text(record, "artefact").unwrap_or_else(|| wanted.to_string());
            g.add(&kind, name, record_text(record, "digest"), &place);
        }
        None => g.add(wanted, name, None, &place),
    }
}

/// The rule a revision that names no weights is refused a bundle under.
pub const NO_WEIGHTS: &str = "serving/a-bundle-with-no-weights";

/// Every artefact the locked revision `rd` needs, from its lock: refused
/// when the revision is not locked, and with every artefact the catalogue
/// gives no digest for.
pub fn build(cat: &Catalogue, rd: &ResolvedDeployment, lock: &Lock) -> Result<Manifest, Vec<Refusal>> {
    if !rd.revision.locked || rd.revision.lock.as_deref() != Some(lock.digest.as_str()) {
        return Err(vec![
            Refusal::new(
                UNLOCKED,
                format!("deployment '{}' is not locked, and a bundle holds what a lock pinned", rd.deployment),
                "the deployment's `lock.yaml`, written by `pact check --lock`".to_string(),
                "no lock".to_string(),
                format!("Lock it first: run `pact check --lock` on deployments/{}, then bundle it.", rd.deployment),
            )
            .at(format!("deployments/{}/lock.yaml", rd.deployment)),
        ]);
    }
    let mut g = Gather {
        found: BTreeSet::new(),
        refusals: Vec::new(),
    };

    // The engines' images and the plugins installed into them.
    for pool in &rd.pools {
        let engine = &pool.engine;
        let place = format!("engines/{}.yaml `image.digest`", engine.name);
        g.add("image", &engine.name, engine.image.as_ref().and_then(|i| i.digest.clone()), &place);
        for plugin in &engine.plugins {
            let place = format!("records/engine-plugins/{plugin}.yaml");
            let digest = cat.records("engine-plugins", plugin).and_then(|r| record_text(r, "digest"));
            g.add("plugin", plugin, digest, &place);
        }
    }

    // The files the lock pinned as inputs: weights, caches, tokenizers.
    for key in lock.inputs.keys() {
        if let Some(name) = key.strip_prefix("records/artefacts/") {
            artefact_record(cat, &mut g, name, "weights");
        }
    }

    // The eval sets and judges of every workspace the gate binds to it.
    for b in crate::gate::bound::bound(cat, &rd.deployment) {
        let r = &b.record;
        if let Some(suite) = &r.suite {
            g.add("eval-set", &r.workspace, Some(suite.digest.clone()), &format!("bindings/{}.yaml `suite.digest`", r.name));
        }
        for judge in &r.judges {
            artefact_record(cat, &mut g, judge, "judge-model");
        }
    }

    // The roots every signature in the bundle is checked against.
    if let Some(profile) = rd.cluster.profile.as_ref().and_then(|p| cat.records("profiles", &p.name)) {
        for root in words(profile.get("signature-roots")) {
            artefact_record(cat, &mut g, &root, "signature-root");
        }
    }

    // A bundle whose engines have nothing to load starts nothing: said here,
    // where the author can write it, before a file is copied.
    if !g.found.iter().any(|a| a.kind == "weights") && !g.refusals.iter().any(|r| r.fact.starts_with("the weights ")) {
        let pools: Vec<&str> = rd.pools.iter().filter(|p| !p.outside).map(|p| p.name.as_str()).collect();
        if let Some(first) = pools.first() {
            g.refusals.push(
                Refusal::new(
                    NO_WEIGHTS,
                    format!(
                        "no setting of pool(s) {} of deployment '{}' names the weights it loads, so a bundle of it would start nothing",
                        pools.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", "),
                        rd.deployment
                    ),
                    "an artefact of the catalogue that is `artefact: weights`, named by a setting of the pool".to_string(),
                    "none of the artefacts the lock lists is weights".to_string(),
                    "Add `records/artefacts/<name>.yaml` with `artefact: weights` and its `sha256:` digest, name it in the \
                     setting the engine loads weights from, and lock the deployment again."
                        .to_string(),
                )
                .on(format!("pools.{first}"))
                .at(format!("deployments/{}/deployment.yaml", rd.deployment)),
            );
        }
    }

    if !g.refusals.is_empty() {
        let mut r = g.refusals;
        r.sort_by(|a, b| (a.rule, &a.fact).cmp(&(b.rule, &b.fact)));
        r.dedup();
        return Err(r);
    }
    Ok(Manifest {
        deployment: rd.deployment.clone(),
        lock: lock.digest.clone(),
        artefacts: g.found.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: accepting 63 hex digits, or uppercase hex, fails
    /// this test.
    #[test]
    fn a_digest_is_sha256_and_sixty_four_lowercase_hex_digits() {
        let d = format!("sha256:{}", "a".repeat(64));
        assert_eq!(file_name(&d), Some(format!("sha256-{}", "a".repeat(64))));
        assert_eq!(hex_of(&format!("sha256:{}", "a".repeat(63))), None);
        assert_eq!(hex_of(&format!("sha256:{}", "A".repeat(64))), None);
        assert_eq!(hex_of(&"a".repeat(64)), None);
    }
}
