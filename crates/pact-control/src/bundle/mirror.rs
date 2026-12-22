//! **What a mirror may collect** (docs/102 §6.7, §10 "mirror would collect a
//! rollback artefact"): an artefact stays while any revision that may still
//! run names it — every live revision, and every retired one still within
//! the deployment's `revision.keeps-previous-for`, which a rollback restores
//! from the mirror with nothing fetched. Unwritten, it is the gate's
//! detection horizon ([`keeps_for`], `crate::change::keep`): the mirror
//! keeps the artefacts as long as the previous revision itself is kept.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;

use super::Manifest;
use crate::observed::MetricSample;
use crate::{Refusal, Tick};

/// The rule a collection of an artefact a revision that may still run names
/// is refused under.
pub const COLLECTS_A_LIVE_ARTEFACT: &str = "serving/a-mirror-collecting-what-a-revision-may-run";

/// One revision's bundle as the mirror holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held<'a> {
    pub manifest: &'a Manifest,
    /// When it stopped running; `None` while it runs.
    pub retired_at: Option<Tick>,
}

/// The manifests of every revision that may still run at `now`: the live
/// ones, and the retired ones within `keeps_previous_for` of their
/// retirement (none, when the deployment keeps no previous revision).
pub fn live<'a>(held: &[Held<'a>], keeps_previous_for: Option<Duration>, now: Tick) -> Vec<&'a Manifest> {
    let keep = keeps_previous_for.map_or(0, |d| d.as_secs());
    let mut out: Vec<&Manifest> = held
        .iter()
        .filter(|h| match h.retired_at {
            None => true,
            Some(at) => keeps_previous_for.is_some() && now <= at.saturating_add(keep),
        })
        .map(|h| h.manifest)
        .collect();
    out.sort_by(|a, b| a.lock.cmp(&b.lock));
    out
}

/// How long the mirror keeps a retired revision's artefacts: the revision
/// fields' `revision.keeps-previous-for` (path → value, as the fields table
/// holds them), else the gate's detection horizon — the longest
/// `holds-if.over` plus the longest window of a sample of `metrics` a hold
/// reads; `None` with neither (no `holds-if`: nothing to detect, nothing
/// kept past retirement). Pass it to [`live`].
pub fn keeps_for(fields: &BTreeMap<String, Value>, metrics: &[MetricSample]) -> Option<Duration> {
    crate::change::keep::keeps_previous_for(&crate::change::plan::settings_of(fields), metrics)
}

/// Whether the mirror must keep the artefact of `digest`: some manifest of
/// `live` names it.
pub fn retains(live: &[&Manifest], digest: &str) -> bool {
    live.iter().any(|m| m.artefacts.iter().any(|a| a.digest == digest))
}

/// May the mirror collect the artefact of `digest`? Refused, naming every
/// revision (by lock digest) and artefact that still name it, when one of
/// `live` does.
pub fn collect(live: &[&Manifest], digest: &str) -> Result<(), Box<Refusal>> {
    let naming: Vec<String> = live
        .iter()
        .flat_map(|m| {
            m.artefacts
                .iter()
                .filter(|a| a.digest == digest)
                .map(move |a| format!("{} '{}' of deployment '{}' at lock {}", a.kind, a.name, m.deployment, m.lock))
        })
        .collect();
    if naming.is_empty() {
        return Ok(());
    }
    Err(Box::new(Refusal::new(
        COLLECTS_A_LIVE_ARTEFACT,
        format!("the artefact {digest} is still named by {}", naming.join("; ")),
        "an artefact no live revision, and none within `keeps-previous-for`, names".to_string(),
        format!("{} revision(s) that may still run name it", naming.len()),
        "Keep it: a rollback restores from the mirror, and nothing is fetched. Collect it once every revision that names it has retired past `keeps-previous-for`.".to_string(),
    )))
}
