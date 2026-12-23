//! The built-in renderers, one module per target. A renderer slice adds one
//! `pub mod <target>;` line and one entry in [`renderers`].
//!
//! Each module is the only place its target is named in Rust; everything else
//! it knows of its target is in that target's record
//! (`records/render-targets/<t>.yaml`).

pub mod aibrix;
pub mod bare_metal;
pub mod dynamo;
pub mod inference_gateway;
pub mod kserve;
pub mod kubernetes;
pub mod lws;
mod pods;
pub mod slurm;

use crate::contract::Renderer;

/// Every built-in renderer, sorted by id.
pub fn renderers() -> Vec<&'static dyn Renderer> {
    let mut all: Vec<&'static dyn Renderer> = vec![&aibrix::Aibrix, &bare_metal::BareMetal, &dynamo::Dynamo, &inference_gateway::INFERENCE_GATEWAY, &kserve::Kserve, &kubernetes::Kubernetes, &lws::Lws, &slurm::Slurm];
    all.sort_by_key(|r| r.id());
    all
}
