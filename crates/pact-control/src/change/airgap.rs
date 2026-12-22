//! **A change on a site with no way out** (docs/102 §6.7, §8.2): on a site
//! whose profile says `egress: none`, a unit starts only from what the site
//! holds, and nothing is fetched. A build or rebuild op (class U or T: it
//! starts units of the target) of a pool whose units need an artefact the
//! target's lock pins and the site does not hold cannot start, and the plan
//! is refused under `serving/an-artefact-the-site-does-not-hold`, naming the
//! op, its pools and every file missing. Ops of class R, A and C (routing,
//! admission, counts) start no unit and still plan.
//!
//! What a pool's units need is read off the target's bundle manifest
//! ([`crate::bundle::manifest`], what its lock pins) and its resolved pools:
//!
//! | Needed by a pool | Manifest entry |
//! |---|---|
//! | its engine's image | kind `image`, named by the engine |
//! | each plugin installed into its engine | kind `plugin`, named by the plugin |
//! | each artefact one of its settings names | an entry of `records/artefacts/` named by the setting's value |
//!
//! Eval sets, judges and signature roots are the gate's, not a unit's: no
//! build waits for them here.
//!
//! What the site holds is every artefact of the bundles it was given that
//! verifies ([`crate::bundle::verify`]: present, and hashing to its digest),
//! by digest. A file that is there and does not verify is not held.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_loader::serving::{Catalogue, text_of};

use super::{OpKind, PlanOp};
use crate::Refusal;
use crate::bundle::{Artefact, Manifest};

/// What reads a bundle's file by its `from`: its bytes, or `None` when it is
/// not there.
pub type ReadFile<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// The rule a build that needs an artefact the site does not hold is refused
/// under.
pub const NOT_HELD: &str = "serving/an-artefact-the-site-does-not-hold";

/// What an air-gapped site's builds need and what it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Site {
    /// Pool → the artefacts its units need, sorted.
    pub needs: BTreeMap<String, Vec<Artefact>>,
    /// The digests of every artefact the site holds, verified.
    pub holds: BTreeSet<String>,
}

/// Whether `rd` runs on a site whose profile says `egress: none`.
pub fn air_gapped(cat: &Catalogue, rd: &ResolvedDeployment) -> bool {
    rd.cluster
        .profile
        .as_ref()
        .and_then(|p| cat.records("profiles", &p.name))
        .and_then(|p| p.get("egress"))
        .and_then(text_of)
        .as_deref()
        == Some("none")
}

/// Pool → the artefacts of `wanted` (the target's manifest) its units need.
pub fn needs(rd: &ResolvedDeployment, wanted: &Manifest) -> BTreeMap<String, Vec<Artefact>> {
    let unit_kinds = |a: &Artefact| !matches!(a.kind.as_str(), "eval-set" | "judge-model" | "signature-root");
    let mut out = BTreeMap::new();
    for pool in &rd.pools {
        let engine = &pool.engine;
        let named: BTreeSet<&str> = engine.settings.iter().map(|s| s.value.trim()).collect();
        let mut need: Vec<Artefact> = wanted
            .artefacts
            .iter()
            .filter(|a| match a.kind.as_str() {
                "image" => a.name == engine.name,
                "plugin" => engine.plugins.contains(&a.name),
                _ => unit_kinds(a) && named.contains(a.name.as_str()),
            })
            .cloned()
            .collect();
        need.sort();
        out.insert(pool.name.clone(), need);
    }
    out
}

/// The digests of `bundle`'s artefacts that verify, as `read` gives the
/// bytes of each (by its `from`).
pub fn held(bundle: &Manifest, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> BTreeSet<String> {
    let failed: BTreeSet<String> = crate::bundle::verify(bundle, read).into_iter().filter_map(|r| r.at.clone()).collect();
    bundle
        .artefacts
        .iter()
        .filter(|a| !failed.contains(&a.from))
        .map(|a| a.digest.clone())
        .collect()
}

/// The site of `rd` under `lock`, holding what `bundles` verify to: `Ok(None)`
/// when the site has a way out (nothing to check); the refusals of the
/// target's manifest when its lock cannot be bundled.
pub fn site(
    cat: &Catalogue,
    rd: &ResolvedDeployment,
    lock: &Lock,
    bundles: &[(Manifest, ReadFile)],
) -> Result<Option<Site>, Vec<Refusal>> {
    if !air_gapped(cat, rd) {
        return Ok(None);
    }
    let wanted = crate::bundle::manifest(cat, rd, lock)?;
    let mut holds = BTreeSet::new();
    for (m, read) in bundles {
        holds.extend(held(m, *read));
    }
    Ok(Some(Site {
        needs: needs(rd, &wanted),
        holds,
    }))
}

/// One refusal per build or rebuild op of `ops` whose pools need an artefact
/// `site` does not hold, in op order.
pub fn refusals(ops: &[PlanOp], site: &Site) -> Vec<Refusal> {
    let mut out = Vec::new();
    for op in ops.iter().filter(|o| matches!(o.op, OpKind::BuildPool | OpKind::Rebuild)) {
        let mut missing: BTreeSet<&Artefact> = BTreeSet::new();
        let mut pools: Vec<&String> = Vec::new();
        for pool in &op.pools {
            let lacks: Vec<&Artefact> = site.needs.get(pool).into_iter().flatten().filter(|a| !site.holds.contains(&a.digest)).collect();
            if !lacks.is_empty() {
                pools.push(pool);
                missing.extend(lacks);
            }
        }
        if missing.is_empty() {
            continue;
        }
        let files: Vec<String> = missing.iter().map(|a| format!("the {} '{}' ({})", a.kind, a.name, a.digest)).collect();
        out.push(
            Refusal::new(
                NOT_HELD,
                format!(
                    "{} {} starts units of {} on a site with no way out, and the site does not hold {}",
                    op.id,
                    op.op.word(),
                    pools.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", "),
                    files.join(", ")
                ),
                format!("every artefact the lock pins for {}, in a bundle the site verified", pools.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", ")),
                format!("{} verified artefact(s) at the site", site.holds.len()),
                "Bring the revision's bundle to the site (`pact bundle`, then `pact bundle --verify` there) and plan again with `--bundle <folder>`. Nothing is fetched.".to_string(),
            )
            .on(format!("pools.{}", pools[0])),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(kind: &str, name: &str, digest: &str) -> Artefact {
        Artefact {
            kind: kind.into(),
            name: name.into(),
            digest: digest.into(),
            from: format!("artefacts/{digest}"),
        }
    }

    /// Mutation, measured: refusing every build when any pool lacks a file
    /// (not reading the op's pools) fails the second assertion.
    #[test]
    fn an_artefact_missing_for_one_pool_refuses_only_its_builds() {
        let site = Site {
            needs: BTreeMap::from([
                ("readers".to_string(), vec![a("image", "e", "sha256:i"), a("weights", "w-r", "sha256:r")]),
                ("writers".to_string(), vec![a("image", "e", "sha256:i"), a("weights", "w-w", "sha256:w")]),
            ]),
            holds: BTreeSet::from(["sha256:i".to_string(), "sha256:r".to_string()]),
        };
        let op = |id: &str, kind: OpKind, pools: &[&str]| {
            let mut o = super::super::plan::blank(kind, "r2");
            o.id = id.into();
            o.pools = pools.iter().map(|p| p.to_string()).collect();
            o
        };
        let ops = vec![
            op("o1", OpKind::Reserve, &["readers", "writers"]),
            op("o2", OpKind::BuildPool, &["readers", "writers"]),
            op("o3", OpKind::Rebuild, &["readers"]),
            op("o4", OpKind::ShiftSplit, &["readers", "writers"]),
        ];
        let r = refusals(&ops, &site);
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(r[0].fact.starts_with("o2 build-pool starts units of 'writers'"), "{}", r[0].fact);
        assert!(r[0].fact.contains("'w-w' (sha256:w)") && !r[0].fact.contains("w-r"), "{}", r[0].fact);
    }
}
