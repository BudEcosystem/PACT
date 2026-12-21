//! **The air-gap bundle** (docs/102 §6.7, §15 test 33): every artefact a
//! locked revision needs, by kind, name and digest, copied from a folder
//! and verified on read. Nothing is fetched.
//!
//! Owner: slice S5. The foundation wrote the types and the stubs; S5 fills
//! the bodies and may add private submodules, and public ones only below the
//! marker at the end of this file.

use pact_loader::serving::Catalogue;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Value, json};

use crate::Refusal;

/// One artefact of a bundle.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Artefact {
    /// A member of the schema's `record.artefact` list.
    pub kind: String,
    pub name: String,
    /// `sha256:`.
    pub digest: String,
    /// Where in the source folder it is read from.
    pub from: String,
}

/// What a bundle holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    pub deployment: String,
    /// The lock digest the bundle is of.
    pub lock: String,
    /// Sorted by (kind, name).
    pub artefacts: Vec<Artefact>,
}

impl Manifest {
    /// Keys in one order, artefacts sorted by kind and name.
    pub fn to_json(&self) -> Value {
        let mut a: Vec<&Artefact> = self.artefacts.iter().collect();
        a.sort();
        json!({
            "deployment": self.deployment,
            "lock": self.lock,
            "artefacts": a.iter().map(|x| json!({
                "kind": x.kind,
                "name": x.name,
                "digest": x.digest,
                "from": x.from,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Every artefact the locked revision `rd` needs, from its lock
/// ([`manifest::build`]).
pub fn manifest(cat: &Catalogue, rd: &ResolvedDeployment, lock: &Lock) -> Result<Manifest, Vec<Refusal>> {
    manifest::build(cat, rd, lock)
}

/// Every way the bundle `read` gives the bytes of does not hold `manifest`:
/// an artefact missing, or one whose digest differs. Empty when it holds
/// ([`check::check`]).
pub fn verify(manifest: &Manifest, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<Refusal> {
    check::check(manifest, read)
}

// ---- S5 submodules ----
pub mod check;
pub mod manifest;
pub mod mirror;
pub use mirror::{collect, retains};
