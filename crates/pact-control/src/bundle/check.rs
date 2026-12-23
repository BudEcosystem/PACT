//! **A bundle, verified on read** (docs/102 §6.7, D17): every artefact the
//! manifest names is read back by its digest and hashed; one that is not
//! there, or whose bytes hash to another digest, is refused by name. And the
//! manifest's own file, `manifest.json`, read strictly.

use std::io::{self, Read};
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::manifest::{DOES_NOT_READ, DOES_NOT_VERIFY, MISSING, NO_DIGEST, hex_of};
use super::{Artefact, Manifest};
use crate::Refusal;

/// The file a bundle's manifest is written to, beside its `artefacts/`.
pub const MANIFEST_FILE: &str = "manifest.json";

/// The rule a manifest file that does not read is refused under.
pub const MANIFEST_DOES_NOT_READ: &str = "cli/a-bundle-manifest-that-does-not-read";

/// `sha256:` and the hex digest of `bytes`.
pub fn sha256(bytes: &[u8]) -> String {
    said(Sha256::digest(bytes).as_slice())
}

/// The digest of the file at `path`, read a piece at a time (weights are
/// larger than memory); `None` when there is no such file.
pub fn digest_of(path: &Path) -> io::Result<Option<String>> {
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut hash = Sha256::new();
    let mut piece = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut piece) {
            Ok(0) => return Ok(Some(said(hash.finalize().as_slice()))),
            Ok(n) => hash.update(&piece[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

fn said(digest: &[u8]) -> String {
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn says(a: &Artefact) -> String {
    format!("the {} '{}' ({})", a.kind, a.name, a.digest)
}

/// What says the digest of a bundle's file by its `from`: `None` when it is
/// not there, an error when it is and cannot be read.
pub type DigestFile<'a> = &'a dyn Fn(&str) -> io::Result<Option<String>>;

/// Every way the files `read` gives the digests of (by each artefact's `from`) do not hold
/// `manifest`, in the manifest's order: an artefact missing, one whose bytes
/// hash to another digest, one the manifest names with no digest. Empty
/// when every artefact verifies.
pub fn check(manifest: &Manifest, read: DigestFile) -> Vec<Refusal> {
    let mut artefacts: Vec<&Artefact> = manifest.artefacts.iter().collect();
    artefacts.sort();
    let mut out = Vec::new();
    for a in artefacts {
        if hex_of(&a.digest).is_none() {
            out.push(
                Refusal::new(
                    NO_DIGEST,
                    format!("the manifest names {} with no digest", says(a)),
                    "`sha256:` and 64 lowercase hex digits".to_string(),
                    format!("'{}'", a.digest),
                    "Build the bundle again with `pact bundle`; a manifest is never written by hand.".to_string(),
                )
                .at(a.from.clone()),
            );
            continue;
        }
        match read(&a.from) {
            Err(e) => out.push(
                Refusal::new(
                    DOES_NOT_READ,
                    format!("'{}', {}, is there and cannot be read: {e}", a.from, says(a)),
                    "a file that can be read".to_string(),
                    e.to_string(),
                    format!("Let '{}' be read by whoever runs this, or replace it if the disk is at fault.", a.from),
                )
                .at(a.from.clone()),
            ),
            Ok(None) => out.push(
                Refusal::new(
                    MISSING,
                    format!("the bundle holds no {}: '{}' is not there", says(a), a.from),
                    format!("the file of {} at '{}'", says(a), a.from),
                    "no such file".to_string(),
                    format!(
                        "Copy the file whose sha256 is {} into the bundle as '{}' (or run `pact bundle` again from a folder that holds it). Nothing is fetched.",
                        a.digest, a.from
                    ),
                )
                .at(a.from.clone()),
            ),
            Ok(Some(got)) => {
                if got != a.digest {
                    out.push(
                        Refusal::new(
                            DOES_NOT_VERIFY,
                            format!("'{}' should be {} and its bytes hash to {got}", a.from, says(a)),
                            a.digest.clone(),
                            got,
                            format!("Replace '{}' with the file whose sha256 is {}.", a.from, a.digest),
                        )
                        .at(a.from.clone()),
                    );
                }
            }
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    deployment: String,
    lock: String,
    artefacts: Vec<ArtefactFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtefactFile {
    kind: String,
    name: String,
    digest: String,
    from: String,
}

/// The rule a manifest that cannot be a revision's whole bundle is refused
/// under: no deployment, a lock that is no `sha256:` digest, no artefact, or
/// no image or no weights.
pub const MANIFEST_INCOMPLETE: &str = "serving/a-bundle-manifest-that-cannot-be-whole";

/// The rule a bundle that lacks an artefact the lock needs (or is of another
/// lock) is refused under, when it is verified against its deployment.
pub const NOT_THE_LOCKS: &str = "serving/a-bundle-that-is-not-the-locks";

/// Every way `bundle` is not the bundle `wanted` (the manifest the lock of
/// its deployment gives): another deployment or lock, or an artefact of
/// `wanted` (by kind, name and digest) it does not list.
pub fn against(bundle: &Manifest, wanted: &Manifest) -> Vec<Refusal> {
    let mut out = Vec::new();
    if bundle.deployment != wanted.deployment || bundle.lock != wanted.lock {
        out.push(
            Refusal::new(
                NOT_THE_LOCKS,
                format!(
                    "the bundle is of deployment '{}' at lock {}, and the deployment is '{}' at lock {}",
                    bundle.deployment, bundle.lock, wanted.deployment, wanted.lock
                ),
                format!("a bundle of '{}' at lock {}", wanted.deployment, wanted.lock),
                format!("'{}' at {}", bundle.deployment, bundle.lock),
                "Build the bundle again from the deployment as locked now.".to_string(),
            )
            .at(MANIFEST_FILE.to_string()),
        );
    }
    for a in &wanted.artefacts {
        if !bundle.artefacts.iter().any(|b| b.kind == a.kind && b.name == a.name && b.digest == a.digest) {
            out.push(
                Refusal::new(
                    NOT_THE_LOCKS,
                    format!("the bundle does not list {}, which the lock needs", says(a)),
                    says(a),
                    "not in the manifest".to_string(),
                    "Build the bundle again with `pact bundle`; a manifest is never written by hand.".to_string(),
                )
                .at(MANIFEST_FILE.to_string()),
            );
        }
    }
    out
}

/// A bundle's `manifest.json`, read strictly: a key it does not know, or one
/// it lacks, is refused naming it; so is a manifest that cannot be a whole
/// bundle (no deployment, a lock that is no `sha256:` digest, no artefact,
/// no image or no weights). Artefacts come back sorted.
pub fn read_manifest(text: &str) -> Result<Manifest, Box<Refusal>> {
    let f: ManifestFile = serde_json::from_str(text).map_err(|e| {
        Box::new(Refusal::new(
            MANIFEST_DOES_NOT_READ,
            format!("{MANIFEST_FILE} does not read: {e}"),
            "the manifest `pact bundle` writes: {deployment, lock, artefacts: [{kind, name, digest, from}]}".to_string(),
            e.to_string(),
            "Build the bundle again with `pact bundle`; a manifest is never written by hand.".to_string(),
        )
        .at(MANIFEST_FILE.to_string()))
    })?;
    let mut artefacts: Vec<Artefact> = f
        .artefacts
        .into_iter()
        .map(|a| Artefact {
            kind: a.kind,
            name: a.name,
            digest: a.digest,
            from: a.from,
        })
        .collect();
    artefacts.sort();
    let mut lacks: Vec<String> = Vec::new();
    if f.deployment.trim().is_empty() {
        lacks.push("no deployment".to_string());
    }
    if hex_of(&f.lock).is_none() {
        lacks.push(format!("a lock '{}' that is no `sha256:` digest", f.lock));
    }
    if artefacts.is_empty() {
        lacks.push("no artefact".to_string());
    }
    for kind in ["image", "weights"] {
        if !artefacts.is_empty() && !artefacts.iter().any(|a| a.kind == kind) {
            lacks.push(format!("no {kind}"));
        }
    }
    if !lacks.is_empty() {
        return Err(Box::new(
            Refusal::new(
                MANIFEST_INCOMPLETE,
                format!("{MANIFEST_FILE} cannot be a revision's whole bundle: it has {}", lacks.join(", ")),
                "the deployment, its lock's `sha256:` digest, and every artefact the lock needs: at least an image and weights".to_string(),
                lacks.join(", "),
                "Build the bundle again with `pact bundle`; a manifest is never written by hand.".to_string(),
            )
            .at(MANIFEST_FILE.to_string()),
        ));
    }
    Ok(Manifest {
        deployment: f.deployment,
        lock: f.lock,
        artefacts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(bytes: &[u8]) -> Manifest {
        let digest = sha256(bytes);
        let image = sha256(b"image");
        Manifest {
            deployment: "d".into(),
            lock: sha256(b"lock"),
            artefacts: vec![
                Artefact {
                    kind: "image".into(),
                    name: "e".into(),
                    from: format!("artefacts/{}", super::super::manifest::file_name(&image).unwrap()),
                    digest: image,
                },
                Artefact {
                    kind: "weights".into(),
                    name: "w".into(),
                    from: format!("artefacts/{}", super::super::manifest::file_name(&digest).unwrap()),
                    digest,
                },
            ],
        }
    }

    /// Mutation, measured: skipping the hash (any bytes of the file pass),
    /// or reading a missing file as empty bytes, fails this test.
    #[test]
    fn an_artefact_verifies_only_when_its_bytes_hash_to_its_digest() {
        let mut m = one(b"weights v1");
        m.artefacts.retain(|a| a.kind == "weights");
        let from = m.artefacts[0].from.clone();
        assert!(check(&m, &|f| Ok((f == from).then(|| sha256(b"weights v1")))).is_empty());
        let missing = check(&m, &|_| Ok(None));
        assert_eq!(missing.iter().map(|r| r.rule).collect::<Vec<_>>(), [MISSING]);
        assert!(missing[0].fact.contains("'w'") && missing[0].fact.contains(&m.artefacts[0].digest), "{}", missing[0].fact);
        let changed = check(&m, &|_| Ok(Some(sha256(b"weights v2"))));
        assert_eq!(changed.iter().map(|r| r.rule).collect::<Vec<_>>(), [DOES_NOT_VERIFY]);
        let shut = check(&m, &|_| Err(io::ErrorKind::PermissionDenied.into()));
        assert_eq!(shut.iter().map(|r| r.rule).collect::<Vec<_>>(), [DOES_NOT_READ]);
    }

    /// Mutation, measured: hashing only the first piece read fails this.
    #[test]
    fn a_file_hashes_in_pieces_to_the_digest_of_the_whole() {
        let path = std::env::temp_dir().join(format!("pact-digest-{}", std::process::id()));
        let bytes: Vec<u8> = (0..(1usize << 20) * 2 + 7).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let got = digest_of(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(got.unwrap(), Some(sha256(&bytes)));
        assert_eq!(digest_of(&path).unwrap(), None);
    }

    /// Mutation, measured: dropping `deny_unknown_fields` from the manifest
    /// file fails this test.
    #[test]
    fn a_manifest_reads_back_what_was_written_and_nothing_else() {
        let m = one(b"x");
        let text = serde_json::to_string(&m.to_json()).unwrap();
        assert_eq!(read_manifest(&text).unwrap(), m);
        let extra = text.replacen("\"deployment\"", "\"also\": 1, \"deployment\"", 1);
        assert_eq!(read_manifest(&extra).unwrap_err().rule, MANIFEST_DOES_NOT_READ);
    }

    /// Mutation, measured: dropping the completeness checks of
    /// `read_manifest` fails the first four assertions; `against` ignoring
    /// an artefact the lock needs fails the last.
    #[test]
    fn a_manifest_that_cannot_be_whole_is_refused() {
        let m = one(b"x");
        let refused = |m: &Manifest| read_manifest(&serde_json::to_string(&m.to_json()).unwrap()).err().map(|r| r.rule);
        assert_eq!(refused(&m), None);
        let mut empty = m.clone();
        empty.artefacts.clear();
        assert_eq!(refused(&empty), Some(MANIFEST_INCOMPLETE));
        let mut bad_lock = m.clone();
        bad_lock.lock = "whatever".into();
        assert_eq!(refused(&bad_lock), Some(MANIFEST_INCOMPLETE));
        let mut no_weights = m.clone();
        no_weights.artefacts.retain(|a| a.kind != "weights");
        assert_eq!(refused(&no_weights), Some(MANIFEST_INCOMPLETE));
        let mut nameless = m.clone();
        nameless.deployment = String::new();
        assert_eq!(refused(&nameless), Some(MANIFEST_INCOMPLETE));
        let mut short = m.clone();
        short.artefacts.retain(|a| a.kind != "image");
        assert_eq!(against(&short, &m).iter().map(|r| r.rule).collect::<Vec<_>>(), [NOT_THE_LOCKS]);
        assert!(against(&m, &m).is_empty());
    }

    #[test]
    fn the_digest_of_nothing_is_the_known_one() {
        assert_eq!(sha256(b""), "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }
}
