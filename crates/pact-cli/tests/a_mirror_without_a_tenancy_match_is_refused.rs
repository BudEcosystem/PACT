//! `callers.<class>.mirrors-to` (docs/102 §6.8; phase 6): a share of a
//! class's calls copied to another deployment, whose answers are read and
//! never returned. The copies carry the callers' prompts, so the mirror
//! keeps them apart at least as finely as the source and keeps them in the
//! source's region (`serving/a-mirror-without-a-tenancy-match`); it names
//! another deployment of the catalogue (`serving/a-mirror-to-no-other-deployment`,
//! foundation F-D1: `mirror.deployment` has no `names:`) and a share above
//! 0 and at most 1 (`serving/a-mirror-share-that-does-not-read`); and the
//! walker plans one hop per class (`walker::mirror::mirrors`). On
//! `tests/trees/serving-callers` over `examples/serving`: chat-b-pd copies a
//! tenth of its interactive calls to moe-pd, on the same site, both caches
//! kept apart by tenant.
//!
//! Mutation, measured: dropping the `kept-apart-by` comparison fails
//! `a_mirror_that_shares_what_the_source_keeps_apart_is_refused`; dropping
//! the region comparison fails `a_mirror_in_another_region_is_refused`;
//! accepting the deployment itself fails
//! `a_mirror_names_another_deployment_of_the_catalogue`.

mod serving_support;

use serving_support::*;

const DEPLOYMENT: &str = "deployments/chat-b-pd/deployment.yaml";
const TENANCY: &str = "serving/a-mirror-without-a-tenancy-match";

fn callers_tree(changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh("mirror");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-callers"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

/// chat-a with a session cache kept apart by `apart` (chat-a's own line: no
/// package sets it).
fn chat_a_keeps(apart: &str) -> (&'static str, &'static str, String) {
    let because = if apart == "nothing" { "    because: one team's own replay box (illustrative)\n" } else { "" };
    (
        "deployments/chat-a/deployment.yaml",
        "route:\n",
        format!(
            "keeps:\n  sessions:\n    kind: kv\n    tiers:\n      device: {{medium: device, scope: unit}}\n    forgets: {{by: lease, after: 60s}}\n    \
             found-by: session-prefix\n    kept-apart-by: {apart}\n{because}    home: together\nroute:\n"
        ),
    )
}

#[test]
fn a_mirror_that_keeps_tenants_apart_on_the_same_site_checks_and_is_planned() {
    let root = callers_tree(&[]);
    let c = check_with(&["--deny-warnings"], &root);
    assert!(c.ok, "{}", c.stdout);
    assert_eq!(c.count(TENANCY), 0);
    let v = run_json(&["walk", &format!("{root}/deployments/chat-b-pd")]);
    assert_eq!(v["mirrors"], serde_json::json!([{"class": "interactive", "to": "moe-pd", "share": 0.1}]), "{v}");
}

#[test]
fn a_mirror_that_shares_what_the_source_keeps_apart_is_refused() {
    let (file, from, to) = chat_a_keeps("nothing");
    let root = callers_tree(&[(file, from, &to), (DEPLOYMENT, "deployment: moe-pd", "deployment: chat-a")]);
    let c = check(&root);
    assert_refused(&c, TENANCY);
    assert_eq!(c.count(TENANCY), 1, "{}", c.stdout);
    assert!(c.stdout.contains("'chat-a' keeps 'sessions' apart by 'nothing'"), "{}", c.stdout);
    // Kept apart by tenant, as the source is: no refusal.
    let (file, from, to) = chat_a_keeps("tenant");
    let root = callers_tree(&[(file, from, &to), (DEPLOYMENT, "deployment: moe-pd", "deployment: chat-a")]);
    assert_eq!(check(&root).count(TENANCY), 0);
}

#[test]
fn a_mirror_in_another_region_is_refused() {
    // chat-pp2 runs on site-b, in region-2; chat-b-pd's calls stay in region-1.
    let root = callers_tree(&[(DEPLOYMENT, "deployment: moe-pd", "deployment: chat-pp2")]);
    let c = check(&root);
    assert_refused(&c, TENANCY);
    assert!(c.stdout.contains("in 'region-2'") && c.stdout.contains("stay in 'region-1'"), "{}", c.stdout);
}

#[test]
fn a_mirror_names_another_deployment_of_the_catalogue() {
    for to in ["chat-b-pd", "no-such-deployment"] {
        let root = callers_tree(&[(DEPLOYMENT, "deployment: moe-pd", &format!("deployment: {to}"))]);
        let c = check(&root);
        assert_refused(&c, "serving/a-mirror-to-no-other-deployment");
        let v = run_in(None, &["walk", &format!("{root}/deployments/chat-b-pd"), "--json"]);
        assert!(!v.stdout.contains(&format!("\"to\": \"{to}\"")), "never planned: {}", v.stdout);
    }
}

#[test]
fn a_share_is_above_nothing_and_at_most_all() {
    for share in ["0", "1.5"] {
        let root = callers_tree(&[(DEPLOYMENT, "share: 0.1", &format!("share: {share}"))]);
        assert_refused(&check(&root), "serving/a-mirror-share-that-does-not-read");
    }
    let root = callers_tree(&[(DEPLOYMENT, "share: 0.1", "share: 1")]);
    assert_eq!(check(&root).count("serving/a-mirror-share-that-does-not-read"), 0);
}
