//! **Substrate drivers beyond Kubernetes** (docs/102 §6.7, §14 row 3b): the
//! plans a batch scheduler's or a service manager's driver follows — a unit
//! whose allocation runs out is replaced at its own revision, with overlap,
//! before it goes.
//!
//! Owner: slice S5. The foundation wrote the types and the stub; S5 fills
//! the body and may add private submodules, and public ones only below the
//! marker at the end of this file.

use std::time::Duration;

use pact_loader::serving::resolved::ResolvedDeployment;

use crate::Tick;
use crate::change::PlanOp;
use crate::observed::Observed;

/// One unit replaced before its allocation runs out.
#[derive(Debug, Clone, PartialEq)]
pub struct Rotation {
    pub unit: String,
    /// The revision label it is replaced at: its own.
    pub revision: String,
    /// When the replacement starts.
    pub replace_at: Tick,
    /// How long old and new serve together.
    pub overlap: Duration,
    pub ops: Vec<PlanOp>,
}

/// The rotations `rd`'s units on the substrate of `record` need, given what
/// is observed: one per job the observed state reports a start for
/// ([`rotation::jobs`], [`rotation::rotate_jobs`]).
pub fn rotate(rd: &ResolvedDeployment, record: &pact_render::TargetRecord, observed: &Observed) -> Vec<Rotation> {
    rotation::rotate_jobs(rd, record, observed, &rotation::jobs(observed))
}

// ---- S5 submodules ----
pub mod rotation;
