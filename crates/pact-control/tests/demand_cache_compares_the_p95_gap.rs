//! The agent-loop cache comparison (docs/101 §5.1, test 13 in the library):
//! a keep the route's starting pool reads holds when its `forgets.after` is
//! at least the demand's **p95** gap — never the mean — and each tier says
//! how long the shared prefix takes to read back when the tier's `reads-at`
//! and the engine keep token's `per-token` are written. The engine's own
//! growing cache, where nothing written covers it, is compared too, and is
//! `unknown`: it writes no `forgets.after`.

mod support;

use pact_control::demand::derive::derive_all;
use pact_control::demand::{Demand, cache, read_trace};
use support::*;

/// The refund desk's demand, read from the fixture trace.
fn demand() -> Demand {
    let root = camino::Utf8PathBuf::from_path_buf(repo()).unwrap();
    let ws = root.join("examples/refund-desk");
    let mut d = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(ws.clone()).load(&ws, &mut d).unwrap();
    let file = root.join("tests/trees/serving-demand/refund-desk-run.json");
    let t = read_trace(&std::fs::read_to_string(&file).unwrap(), file.as_str()).unwrap();
    derive_all(&node, Some(&t), Some("refund-desk")).unwrap().remove(0).demand
}

fn comparisons(dir: &camino::Utf8Path, deployment: &str) -> Vec<pact_control::demand::CacheComparison> {
    let c = checked(dir);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, _) = compile(&c, deployment);
    let cat = c.catalogue();
    cache::compare(&demand(), &rd, Some(&cat))
}

/// Mutation, measured: holding `forgets.after` to the median gap (10s; the
/// mean, 15.025s, is below 30s as well) says the 30s cache holds and fails
/// this; holding it to the largest gap (48s) fails it on the printed gap,
/// and the CLI test's 46s copy fails on the verdict.
#[test]
fn a_cache_that_forgets_before_the_p95_gap_is_cold() {
    let held = comparisons(&overlay("", &[]), "chat-b-pd");
    let c = held.iter().find(|c| c.keep == "conversations").expect("the readers read the conversation cache");
    assert_eq!((c.forgets_after.as_deref(), c.gap_p95.as_deref(), c.holds), (Some("60s"), Some("45s"), Some(true)));
    assert!(c.says.starts_with("holds:"), "{}", c.says);

    let dir = overlay("", &[("deployments/chat-b-pd/deployment.yaml", "forgets: {after: 60s}", "forgets: {after: 30s}")]);
    let cold = comparisons(&dir, "chat-b-pd");
    let c = cold.iter().find(|c| c.keep == "conversations").unwrap();
    assert_eq!(c.holds, Some(false));
    assert!(c.says.starts_with("cold:") && c.says.contains("first-reply-within"), "{}", c.says);
}

/// Mutation, measured: dividing by the tier's `writes-at` (12 GB/s) instead
/// of its `reads-at` fails this.
#[test]
fn a_tier_says_how_long_the_shared_prefix_takes_to_read_back() {
    let dir = overlay(
        "",
        &[
            ("engines/token-engine-b.yaml", "its own paged cache, which grows with the requests in flight (illustrative)\n    grows: yes", "its own paged cache, which grows with the requests in flight (illustrative)\n    grows: yes\n    per-token: 160 KiB"),
            ("deployments/chat-b-pd/deployment.yaml", "host: {holds: 256 GiB}", "host: {holds: 256 GiB, reads-at: 25 GB/s, writes-at: 12 GB/s}"),
        ],
    );
    let all = comparisons(&dir, "chat-b-pd");
    let c = all.iter().find(|c| c.keep == "conversations").unwrap();
    let tiers: Vec<(&str, Option<&str>)> = c.tiers.iter().map(|(t, r)| (t.as_str(), r.as_deref())).collect();
    // 3380 tokens × 160 KiB ÷ 25 GB/s = 0.02215 s
    assert_eq!(tiers, [("device", None), ("host", Some("0.022s")), ("nvme", None), ("remote", None)]);

    let c = checked(&dir);
    let (rd, _) = compile(&c, "chat-b-pd");
    let bare = cache::compare_cache(&demand(), &rd);
    assert!(bare.iter().all(|c| c.tiers.iter().all(|(_, r)| r.is_none())));
}

/// Mutation, measured: skipping the engine's own keep where no written keep
/// covers it leaves `chat-a` with no comparison and fails this.
#[test]
fn the_engines_own_cache_is_compared_and_unknown() {
    let own = comparisons(&overlay("", &[]), "chat-a");
    assert_eq!(own.len(), 1, "{own:?}");
    assert_eq!(own[0].keep, "kv on together (the engine's own)");
    assert_eq!(own[0].holds, None);
    assert!(own[0].says.starts_with("unknown:"));

    let pd = comparisons(&overlay("", &[]), "chat-b-pd");
    assert_eq!(pd.iter().map(|c| c.keep.as_str()).collect::<Vec<_>>(), ["conversations"]);
}

/// Mutation, measured: printing a prefix-reuse word of its own instead of
/// `figures::prefix_reuse`'s fails this.
#[test]
fn prefix_reuse_is_what_the_figures_read_off_the_deployment() {
    let c = checked(&overlay("", &[]));
    let (rd, _) = compile(&c, "chat-b-pd");
    let (word, why) = pact_control::figures::prefix_reuse(&rd);
    let all = cache::compare_cache(&demand(), &rd);
    assert!(all.iter().all(|x| x.prefix_reuse == format!("{}: {why}", word.word())));
}
