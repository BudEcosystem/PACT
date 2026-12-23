//! **The control plane's pure halves** (docs/102 §6.4-§6.11, §8; docs/101 §5,
//! §7.1; phases 3, 3b and 4).
//!
//! Everything a walker, an engine agent, a controller, a gateway, a
//! reconciler, a substrate driver or an eval gate DECIDES, written as
//! functions from data to data and ops. Nothing here applies anything, calls
//! a cluster, reads a clock, reads the environment or touches the network:
//! time is always an input (a [`Tick`] or a duration written in an input
//! file). The pieces that run are not built in these phases.
//!
//! | Module | What it decides | Owner |
//! |---|---|---|
//! | [`observed`] | the observed state a control plane reads back, as a strict file format | foundation, then S6 |
//! | [`change`] | the diff over observed state, change classes, drift, fencing, faults (S6); the planner, its op DAG, holds, supersede and restore (S7) | S6, S7 |
//! | [`gate`] | the eval gate: which gate a change needs, verdict keys, holds | S9 |
//! | [`laws`] | the control laws: counts and tuned values, one writer per field | S8 |
//! | [`walker`] | the walker's planning function: hops, dispatch, choosers, billing | S2 |
//! | [`agent`] | the engine agent's verb kernel: realisation, `describe`, the start-up ladder | S3 |
//! | [`demand`] | demand derived from a workspace and an eval trace | S1 |
//! | [`figures`] | published figures, prefix reuse, binding against measured rows | S4 |
//! | [`substrate`] | substrate drivers beyond Kubernetes: rotation with overlap | S5 |
//! | [`bundle`] | the air-gap bundle: artefacts by digest, verified on read | S5 |
//!
//! Every type and every function signature at the top of a module was
//! written by the foundation as the cross-slice API; each delegates to the
//! body its slice wrote in a submodule of the same module, and callers in
//! other modules reach a slice's work only through those signatures. Every
//! enum that is a closed kernel of `spec/kernel.yaml` has `WORDS` and
//! `word()`.
//!
//! Vendor-neutral: nothing here names an engine, a connector, a render target
//! or a hardware vendor; it reads records and resolved tokens.

pub mod agent;
pub mod bundle;
pub mod change;
pub mod demand;
pub mod figures;
pub mod gate;
pub mod laws;
pub mod observed;
pub mod settle;
pub mod substrate;
pub mod walker;

/// Refusals are data, everywhere: the render crate's type, so a plan and a
/// render say "no" the same way.
pub use pact_render::Refusal;

/// This crate's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The version of the planner's reading of a revision. A revision's lock
/// `needs:` it as `reconciler`; equal to
/// `pact_loader::serving::lock::RECONCILER_VERSION`, held by a test.
pub const RECONCILER_VERSION: u32 = 1;

/// A logical time: seconds since an origin the input file chose. Nothing here
/// reads a clock.
pub type Tick = u64;

/// A length of time as an author writes one (`30s`, `5m`, `250ms`), read by
/// the specification's own duration reader, so a length means one thing in
/// every input file and every catalogue file.
pub fn duration(text: &str) -> Option<std::time::Duration> {
    let node = pact_doc::Node::str(text.trim(), pact_diag::Span::whole_file("a length of time"));
    match pact_schema::coerce::check(&node, &pact_schema::Ty::Duration) {
        Some(pact_schema::coerce::Coerced::Duration(ms)) => Some(std::time::Duration::from_millis(ms)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: either constant moved alone fails this test.
    #[test]
    fn the_reconciler_version_is_the_one_the_lock_needs() {
        assert_eq!(RECONCILER_VERSION, pact_loader::serving::lock::RECONCILER_VERSION);
        assert_eq!(
            pact_loader::serving::lock::needs().get("reconciler").map(String::as_str),
            Some(RECONCILER_VERSION.to_string().as_str())
        );
    }

    /// Mutation, measured: reading the number as seconds fails the second
    /// assertion; accepting a word that is no length fails the last.
    #[test]
    fn a_length_of_time_is_read_as_the_specification_reads_it() {
        assert_eq!(duration("30s"), Some(std::time::Duration::from_secs(30)));
        assert_eq!(duration("250ms"), Some(std::time::Duration::from_millis(250)));
        assert_eq!(duration("5m"), Some(std::time::Duration::from_secs(300)));
        assert_eq!(duration("soon"), None);
    }
}
