//! **Renderers** (docs/102 §6.3, C4): a resolved deployment written out as
//! the objects a target reads, and phase-tagged ops that would apply them.
//!
//! | Module | What it is |
//! |---|---|
//! | [`contract`] | the types every renderer speaks: modes, phases, pieces, objects, ops, refusals, the [`Renderer`] trait |
//! | [`record`] | a render-target (or substrate) record, read; slots chosen by the target's version |
//! | [`write`] | the [`Writer`]: the only way a renderer writes, through its record's slots |
//! | [`harness`] | [`render`]: the generic rules — fields to targets, mode fallback, coverage, never fields, carried-by, co-writers, research, order |
//! | [`names`] | object names and the standard pod labels |
//! | [`launch`] | a pool's arguments, environment and files, every reference filled in |
//! | [`kube`] | the pod template the container-running targets share |
//! | [`yaml`] | the YAML emitter |
//! | [`targets`] | the built-in renderers, one module per target |
//!
//! Nothing here applies anything, calls a cluster, reads a clock or touches
//! the network; and nothing outside [`targets`] names a target, an engine or
//! a vendor.

pub mod contract;
pub mod harness;
pub mod kube;
pub mod launch;
pub mod names;
pub mod record;
pub mod targets;
pub mod write;
pub mod yaml;

pub use contract::*;
pub use harness::render;
pub use record::TargetRecord;
pub use write::{Draft, Writer};

use pact_loader::serving::resolved::RESOLVED_VERSION;
use sha2::{Digest, Sha256};

/// This crate's version, in the compiler's identity.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Every built-in renderer, sorted by id.
pub fn renderers() -> Vec<&'static dyn Renderer> {
    targets::renderers()
}

/// The built-in renderer whose id is `id` (a record's `renderer:`).
pub fn renderer(id: &str) -> Option<&'static dyn Renderer> {
    renderers().into_iter().find(|r| r.id() == id.trim())
}

/// The identity of the compiler a revision is locked to: this crate's
/// version, the resolved deployment's version, and each built-in renderer's
/// id and version. The git commit is not part of it: a renderer whose output
/// changes bumps its `version()`.
pub fn compiler_id() -> CompilerId {
    let mut text = format!("pact-render {VERSION}\nresolved {RESOLVED_VERSION}\n");
    // Sorted here too, so the identity never depends on the order the
    // registry lists its renderers in.
    let mut ids: Vec<(&str, u32)> = renderers().iter().map(|r| (r.id(), r.version())).collect();
    ids.sort_unstable();
    for (id, version) in ids {
        text.push_str(&format!("renderer {id} {version}\n"));
    }
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    CompilerId {
        version: VERSION.to_string(),
        digest: format!("sha256:{:x}", h.finalize()),
    }
}
