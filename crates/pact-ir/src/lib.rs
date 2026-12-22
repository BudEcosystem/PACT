//! **The optimiser IR** (docs/102 §7; docs/101 §7.4, §11 phase 5; phases 5
//! and 6).
//!
//! One node and hyperedge vocabulary from an agent's graph (L0) down to
//! kernels (L6), one lowering relation between levels, choice nodes where a
//! `decided:` entry chose, a demand vector with provenance on every node and
//! edge, and legality per render target — built ON TOP of a deployment's
//! resolved form ([`pact_loader::serving::resolved`]), never replacing it:
//! checking, diffing, rendering and live change keep reading the resolved
//! deployment. The IR is a compiled artefact keyed by `(spec digest, lock
//! digest)`; it is never a kind, never a lock input, and its digest never
//! joins a revision's.
//!
//! Pure functions and data only. Nothing here applies anything, calls a
//! cluster, reads a clock, reads the environment or touches the network:
//! time is an input ([`pact_control::Tick`]), and a proposal is a spec patch
//! returned as data — never a write.
//!
//! | Module | What it holds | Owner |
//! |---|---|---|
//! | [`ir`] | the IR's types, its JSON and digest, versions and admission, `spec/serving-ir.yaml` read | foundation (S1 adds helpers below its marker) |
//! | [`build`] | the builder: L2–L4, R, O from the resolved deployment; L0, L1; L5, L6; choices; legality; costs | foundation (`mod.rs`), S1, S2, S7 |
//! | [`invariants`] | the structural invariants (lowering, V16–V19) and conservation (V14, V15) | foundation (`mod.rs`), S1, S6 |
//! | [`rewrite`] | rewrite records read, matched, conditions held, patches instantiated and applied | S3 |
//! | [`optimise`] | the optimiser interface: propose, evaluate, accept, the ledger, per-level targets | S4 |
//! | [`predict`] | the named predictors, the only things that predict | S5 |
//! | [`plan`] | `pact plan`: a recommended deployment for a demand, never bound | S5 |
//! | [`pushdown`] | an agent's ceilings and where they trip, on the agent's loop and on its served form | S6 |
//! | [`profile`] | the L5/L6 observation format, read strictly | foundation, then S7 |
//! | [`testing`] | hand-built IRs for unit tests | foundation |
//!
//! Every type and every signature at the top of a module was written by the
//! foundation as the cross-slice API; each delegates to the body its slice
//! writes in a submodule, and callers in other modules reach a slice's work
//! only through those signatures. Every closed word list here is one list
//! with a kernel of `spec/kernel.yaml` (`WORDS`, held by
//! `every_closed_kernel_is_one_list_and_counted`).
//!
//! Vendor-neutral: nothing here names an engine, a connector, a render target
//! or a hardware vendor, and nothing branches on an engine, package,
//! rewrite, predictor, profile or target name — only on resolved tokens,
//! record fields and closed-kernel words. No source file under `src/` quotes
//! three or more kernel operation names (`there_is_one_kernel_table`): an
//! operation is read from `spec/serving-ir.yaml`, never spelled in Rust.

pub mod build;
pub mod invariants;
pub mod ir;
pub mod optimise;
pub mod plan;
pub mod predict;
pub mod profile;
pub mod pushdown;
pub mod rewrite;
#[doc(hidden)]
pub mod testing;

/// Refusals are data, everywhere: the render crate's type, so the IR, a
/// proposal and a render say "no" the same way.
pub use pact_render::Refusal;

/// This crate's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
