//! **The agent-loop cache comparison** (docs/101 §5.1): does step *k+1* of a
//! session re-read step *k*'s cache, or is every step served cold?
//!
//! For every keep the route's starting pool reads — a `keeps.<k>` whose
//! `home` is that pool (or that names no home, so it is held beside the pools
//! that read it), or that a hand-off feeds into it; and, when no written keep
//! of its kind is read there, the engine's own growing keep on that pool —
//! `forgets.after` is held to the demand's **p95** gap with
//! [`pact_loader::serving::demand::cache_holds`], never to the mean. A keep
//! that writes no `forgets.after`, or a demand with no measured gap, is
//! `unknown`.
//!
//! For each tier, the time to read the shared prefix back is
//! `shared-prefix-tokens × per-token ÷ reads-at`: the least prefix every step
//! repeats, the engine's keep token's `per-token` and the tier's `reads-at`
//! (read from the catalogue, [`compare`]). Any of the three missing is
//! `unknown`.
//!
//! Prefix reuse is what [`crate::figures::prefix_reuse`] reads off the
//! deployment; it is printed here, never worked out again.
//!
//! Comparisons are sorted by keep name.

use pact_doc::Node;
use pact_loader::serving::capability::{self, Lookup};
use pact_loader::serving::demand::{byte_rate, cache_holds, per_token_bytes, seconds as length};
use pact_loader::serving::resolved::{KeepNode, ResolvedDeployment};
use pact_loader::serving::{Catalogue, at, text_of};
use serde_json::{Value, json};

use super::{CacheComparison, Demand, spread};

/// [`compare`] with no catalogue: every tier's read-back time is unknown.
pub fn compare_cache(demand: &Demand, rd: &ResolvedDeployment) -> Vec<CacheComparison> {
    compare(demand, rd, None)
}

/// Each kept cache the route's starting pool reads, against `demand`'s p95
/// gap; with the catalogue `rd` was compiled from, each tier's time to read
/// the shared prefix back.
pub fn compare(demand: &Demand, rd: &ResolvedDeployment, cat: Option<&Catalogue>) -> Vec<CacheComparison> {
    let (reuse, why) = crate::figures::prefix_reuse(rd);
    let prefix_reuse = format!("{}: {why}", reuse.word());
    let gap = demand.turns.as_ref().map(|t| t.gap_seconds).filter(|g| g.samples > 0).map(|g| g.p95);
    let prefix = demand.reuse.map(|r| r.at_least);
    let starting = starting_pools(rd);
    let deployment = cat.and_then(|c| c.deployment(&rd.deployment));
    let mut out = Vec::new();
    let mut kinds_read: Vec<(String, String)> = Vec::new();
    for keep in &rd.keeps {
        let Some(pool) = starting.iter().find(|p| reads(rd, keep, p)) else {
            continue;
        };
        if let Some(kind) = &keep.kind {
            kinds_read.push((pool.clone(), kind.clone()));
        }
        let home = keep.home.clone().unwrap_or_else(|| pool.clone());
        let per_token = keep.kind.as_deref().and_then(|k| per_token_of(cat, rd, &home, k));
        let tiers = keep
            .tiers
            .iter()
            .map(|t| {
                let rate = deployment
                    .and_then(|d| at(d, &format!("keeps.{}.tiers.{}.reads-at", keep.name, t.name)))
                    .and_then(text_of)
                    .and_then(|r| byte_rate(&r));
                (t.name.clone(), read_back(prefix, per_token, rate))
            })
            .collect();
        out.push(one(keep.name.clone(), keep.forgets_after.clone(), gap, tiers, &prefix_reuse));
    }
    // The engine's own growing keep on a starting pool no written keep covers.
    for pool in &starting {
        let Some(p) = rd.pools.iter().find(|p| &p.name == pool) else { continue };
        // What the engine keeps on its own is its record's, whether or not
        // the deployment names it; without the catalogue, what it resolved.
        let mut own: Vec<String> = match cat {
            Some(c) => capability::available(c, &capability::Key::engine(&p.engine.name), "keeps")
                .into_iter()
                .map(str::to_string)
                .collect(),
            None => p.engine.tokens.iter().filter(|t| t.section == "keeps").map(|t| t.name.clone()).collect(),
        };
        own.sort();
        own.dedup();
        for kind in &own {
            if kinds_read.iter().any(|(q, k)| q == pool && k == kind) || !grows(cat, rd, pool, kind) {
                continue;
            }
            let name = format!("{kind} on {pool} (the engine's own)");
            out.push(one(name, None, gap, Vec::new(), &prefix_reuse));
        }
    }
    out.sort_by(|a, b| a.keep.cmp(&b.keep));
    out
}

/// One comparison, and what it says.
fn one(
    keep: String,
    forgets_after: Option<String>,
    gap: Option<f64>,
    tiers: Vec<(String, Option<String>)>,
    prefix_reuse: &str,
) -> CacheComparison {
    let after = forgets_after.as_deref().and_then(length);
    let holds = match (after, gap) {
        (Some(a), Some(g)) => Some(cache_holds(a, g)),
        _ => None,
    };
    let gap_p95 = gap.map(spread::seconds);
    let says = match (holds, &forgets_after, &gap_p95) {
        (Some(true), Some(a), Some(g)) => format!(
            "holds: an entry is kept {a} and ninety-five gaps in a hundred are {g} or shorter, so step k+1 re-reads step k's cache"
        ),
        (Some(false), Some(a), Some(g)) => format!(
            "cold: an entry is forgotten after {a} and the p95 gap is {g}, so this deployment serves every step cold, and `first-reply-within` is measured against the cold figure"
        ),
        (_, None, _) => format!("unknown: '{keep}' writes no `forgets.after`, so whether it outlasts the gap between turns cannot be said"),
        _ => "unknown: no gap between turns was measured (no trace, or no run of two steps)".to_string(),
    };
    CacheComparison {
        keep,
        forgets_after,
        gap_p95,
        holds,
        tiers,
        prefix_reuse: prefix_reuse.to_string(),
        says,
    }
}

/// `CacheComparison` as JSON, keys in one order.
pub fn to_json(c: &CacheComparison) -> Value {
    json!({
        "keep": c.keep,
        "forgets-after": c.forgets_after,
        "gap-p95": c.gap_p95,
        "holds": c.holds,
        "tiers": c.tiers.iter().map(|(t, r)| json!({"tier": t, "reads-back-prefix-in": r})).collect::<Vec<_>>(),
        "prefix-reuse": c.prefix_reuse,
        "says": c.says,
    })
}

/// The pools that run the route's first work (and every other it starts at),
/// sorted.
fn starting_pools(rd: &ResolvedDeployment) -> Vec<String> {
    let starts: Vec<&String> = rd.route.starts_at.iter().chain(rd.route.also_starts_at.iter()).collect();
    let mut pools: Vec<String> =
        rd.pools.iter().filter(|p| p.runs.iter().any(|w| starts.contains(&w))).map(|p| p.name.clone()).collect();
    pools.sort();
    pools.dedup();
    pools
}

/// Whether `pool` reads `keep`: it is its home, the keep names no home, or a
/// hand-off carries the keep into it.
fn reads(rd: &ResolvedDeployment, keep: &KeepNode, pool: &str) -> bool {
    match &keep.home {
        Some(h) if h == pool => true,
        None => true,
        Some(_) => rd
            .hand_offs
            .iter()
            .any(|h| h.from.as_deref() == Some(keep.name.as_str()) && h.to.as_deref() == Some(pool)),
    }
}

/// The engine keep token of `kind` on `pool`, from the catalogue.
fn keep_token<'a>(cat: Option<&Catalogue<'a>>, rd: &ResolvedDeployment, pool: &str, kind: &str) -> Option<&'a Node> {
    let cat = cat?;
    let engine = &rd.pools.iter().find(|p| p.name == pool)?.engine;
    match capability::lookup(cat, &engine.name, "keeps", kind) {
        Lookup::Listed(token) => Some(token.node),
        _ => None,
    }
}

/// What one token of `kind` takes on `pool`'s engine, in bytes.
fn per_token_of(cat: Option<&Catalogue>, rd: &ResolvedDeployment, pool: &str, kind: &str) -> Option<u64> {
    keep_token(cat, rd, pool, kind).and_then(|t| t.get("per-token")).and_then(text_of).and_then(|t| per_token_bytes(&t))
}

/// Whether the engine's own keep of `kind` on `pool` grows with the requests
/// in flight; without a catalogue every keep the engine lists is counted.
fn grows(cat: Option<&Catalogue>, rd: &ResolvedDeployment, pool: &str, kind: &str) -> bool {
    if cat.is_none() {
        return true;
    }
    keep_token(cat, rd, pool, kind).and_then(|t| t.get("grows")).and_then(text_of).as_deref() == Some("yes")
}

/// The time to read `prefix` tokens of `per_token` bytes back at `rate`
/// bytes a second.
fn read_back(prefix: Option<f64>, per_token: Option<u64>, rate: Option<f64>) -> Option<String> {
    let (p, b, r) = (prefix?, per_token?, rate?);
    (r > 0.0).then(|| spread::seconds((p * b as f64 / r * 1000.0).round() / 1000.0))
}
