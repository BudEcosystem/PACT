//! **The bound set** of a deployment (docs/101 §7.1, docs/102 §6.11): the
//! workspaces whose evals a change of it must pass.
//!
//! A workspace is bound **directly** when one of its agents is bound
//! (`bindings/<w>.yaml` `binds[].model`) to a model whose row names the
//! deployment under `served-by`. It is bound **through a fallback** when one
//! of its agents is bound to a model served by another deployment whose
//! callers may fall back (`callers.<c>.falls-back-to`) to a model this one
//! serves: its calls can reach this deployment, so a fallback is a second
//! binding (doc 101 test 24). A workspace bound both ways is bound directly.
//!
//! The set is read in `pact-loader` ([`pact_loader::serving::bindings`]), so
//! the gate, the air-gap bundle, the edge profile's checks and the lock of an
//! air-gapped revision all read one bound set.
//!
//! Owner: slice S9.

pub use pact_loader::serving::bindings::{Bound, Via, bound, deployments_of, fallbacks_of, moved_by, served_by};
