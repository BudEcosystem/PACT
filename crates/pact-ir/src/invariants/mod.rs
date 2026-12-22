//! **The IR's invariants** (docs/102 §7.4; plan §3.4, §4.1, §4.6).
//!
//! Owner: the foundation wrote this file; it is shared after it. Each
//! invariant is checked by the submodule its slice owns:
//!
//! | Submodule | Owner | Holds |
//! |---|---|---|
//! | `structure::check` | S1 | lowering acyclic and strictly downward; V16 (the IR lifts back to the spec); V17 (no route edge finer than `request` across pools); V18 (every may-edge has a completion); V19 (ports meet or an enforcer is between); a choice with a legal alternative |
//! | `conservation::check` | S6 | V14 (origin labels across every lowering); V15 (meters across every lowering) |
//!
//! The rule ids are the constants of [`crate::ir`]. An IR violating any
//! carries the refusal; [`check`] never panics and never mends.

use crate::Refusal;
use crate::ir::Ir;

pub mod conservation;
pub mod structure;

/// Every refusal of `ir`'s invariants: the structural ones, then
/// conservation.
pub fn check(ir: &Ir) -> Vec<Refusal> {
    let mut out = structure::check(ir);
    out.extend(conservation::check(ir));
    out
}
