//! A deployment that scales to zero is priced at a measured throughput
//! (docs/102 §17.12; phase 6): a pool whose `at-least` is 0 costs nothing
//! idle and is priced **while serving** — the devices of the members it
//! wakes with (`wakes-with:`, else one) × the class's price ÷ the measured
//! throughput — labelled `when-serving`, with what it costs idle beside it.
//! Never 0 or absent when a price and a throughput are known; unknown, and
//! said why, when no throughput was measured. On
//! `tests/trees/serving-figures` over `examples/serving`: chat-b-pd's two
//! pools of two `gpu-80g` devices a member, at 2.5 USD an hour each,
//! measured at 12 requests a second. Every figure is illustrative.
//!
//! Mutation, measured: pricing a sleeping pool at its floor (0 members, the
//! phase-4 behaviour) fails `a_pool_that_sleeps_is_priced_while_it_serves`
//! (its devices count 0 and the cost to serve is the writers' alone);
//! ignoring `wakes-with:` fails the four-device count; dropping the reason
//! fails `with_no_measured_throughput_it_is_unknown_and_says_why`.

mod serving_support;

use serde_json::{Value, json};
use serving_support::*;

const READERS: &str = "readers: {at-least: 1, at-most: 8, follows: queue-depth}";

fn figures_tree(changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh("zero");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-figures"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    let root = dst.to_string_lossy().into_owned();
    remeasured(&root, "chat-b-pd");
    root
}

fn cost_to_serve(root: &str) -> Value {
    let c = check_with(&["--deny-warnings"], root);
    assert!(c.ok, "{}", c.stdout);
    let r = run_in(None, &["publish", &format!("{root}/deployments/chat-b-pd"), "--json"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    r.json()["rows"][0].clone()
}

fn device<'a>(report: &'a Value, pool: &str) -> &'a Value {
    report["devices"].as_array().unwrap().iter().find(|d| d["pool"] == pool).expect("the pool is priced")
}

#[test]
fn a_pool_that_sleeps_is_priced_while_it_serves() {
    let root = figures_tree(&[(
        "deployments/chat-b-pd/deployment.yaml",
        READERS,
        "readers: {at-least: 0, at-most: 8, follows: queue-depth, wakes-with: 2}",
    )]);
    let row = cost_to_serve(&root);
    let report = &row["cost-to-serve"];
    let readers = device(report, "readers");
    assert_eq!(readers["count"], 4, "two members of two devices, woken together: {report}");
    assert_eq!(readers["priced"], "when-serving");
    assert_eq!(readers["when-idle"], 0);
    assert_eq!(readers["per-hour"], "10 USD");
    let writers = device(report, "writers");
    assert_eq!((writers["priced"].clone(), writers["when-idle"].clone()), (json!("at-floor"), json!(2)));
    assert_eq!(report["per-hour"], "15 USD", "while serving");
    assert_eq!(report["when-idle-per-hour"], "5 USD", "idle, only the writers' floor");
    // 15 USD an hour over 12 requests a second.
    assert_eq!(report["per-million"]["requests"], "347.222 USD");
}

#[test]
fn without_wakes_with_one_member_wakes() {
    let root = figures_tree(&[("deployments/chat-b-pd/deployment.yaml", READERS, "readers: {at-least: 0, at-most: 8, follows: queue-depth}")]);
    let row = cost_to_serve(&root);
    let readers = device(&row["cost-to-serve"], "readers");
    assert_eq!(readers["count"], 2, "{readers}");
    assert_eq!(readers["per-hour"], "5 USD");
}

#[test]
fn every_pool_asleep_costs_nothing_idle_and_something_serving() {
    let root = figures_tree(&[
        ("deployments/chat-b-pd/deployment.yaml", READERS, "readers: {at-least: 0, at-most: 8, follows: queue-depth}"),
        (
            "deployments/chat-b-pd/deployment.yaml",
            "writers: {at-least: 1, at-most: 16, follows: running-requests}",
            "writers: {at-least: 0, at-most: 16, follows: running-requests}",
        ),
    ]);
    let report = cost_to_serve(&root)["cost-to-serve"].clone();
    assert_eq!(report["when-idle-per-hour"], "0 USD");
    assert_eq!(report["per-hour"], "10 USD", "never 0 when a price and a throughput are known: {report}");
    assert_ne!(report["per-unit"]["requests"], "0 USD");
}

#[test]
fn with_no_measured_throughput_it_is_unknown_and_says_why() {
    let root = figures_tree(&[
        ("deployments/chat-b-pd/deployment.yaml", READERS, "readers: {at-least: 0, at-most: 8, follows: queue-depth}"),
        ("measurements/chat-b-pd.yaml", "throughput:\n  requests: 12\n  text-tokens: 52000\n", ""),
    ]);
    let row = cost_to_serve(&root);
    assert_eq!(row["cost-to-serve"], Value::Null);
    let why = row["unknown-because"]["cost-to-serve"].as_str().expect("why it is unknown");
    assert!(why.contains("states no `throughput:`") && why.contains("pool 'readers' sleeps when idle"), "{why}");
    let text = run_in(None, &["publish", &format!("{root}/deployments/chat-b-pd")]);
    assert!(text.stdout.contains("cost to serve: unknown (`measurements/chat-b-pd.yaml` states no `throughput:`"), "{}", text.stdout);
}
