//! **Replica bounds above 2^53 are held exactly** (phase-1 deferral, taken in
//! phases 3-4 by S8; docs/101 §8.1 rule 7).
//!
//! A count is a whole number, and the schema reads an integer as a signed
//! 64-bit one; the checker used to multiply counts as doubles, which past
//! 2^53 cannot tell one count from the next, and took any least count above
//! 2^52 to be "growing without end". So `at-least: 9007199254740993` (2^53 + 1)
//! was refused as bounds that cannot hold, and a ratio over such a count
//! was off by one. The replica solver now takes every product exactly
//! (`fit::Proportion`: counts as whole numbers, ratios and shares of a device
//! as the decimals written), so such bounds hold where they hold and are
//! refused where they do not.
//!
//! Mutation, measured: putting back `ENDLESS = 1 << 52` fails
//! `bounds_above_two_to_the_fifty_three_hold_together`; putting back the
//! double product for `of ≤ most × to` (`(most * most_to as f64).floor()`)
//! fails it too (the cap reads 2^53 and the least 2^53 + 1 crosses it).

mod serving_support;

use serving_support::{check, compile, edited_example};

const RULE: &str = "serving/replicas-that-cannot-all-hold";
const PD: &str = "deployments/chat-b-pd/deployment.yaml";
const BIG: &str = "9007199254740993";

fn edits(readers_least: &str, writers_most: &str) -> Vec<(&'static str, String, String)> {
    vec![
        (
            PD,
            "readers: {at-least: 1, at-most: 8, follows: queue-depth}".to_string(),
            format!("readers: {{at-least: {readers_least}, at-most: {BIG}, follows: queue-depth}}"),
        ),
        (
            PD,
            "writers: {at-least: 1, at-most: 16, follows: running-requests}".to_string(),
            format!("writers: {{at-least: 1, at-most: {writers_most}, follows: running-requests}}"),
        ),
        (
            PD,
            "{of: readers, to: writers, at-least: 0.25, at-most: 4}".to_string(),
            "{of: readers, to: writers, at-least: 0.25, at-most: 1}".to_string(),
        ),
        (PD, "  devices-at-most: 48\n".to_string(), String::new()),
    ]
}

fn edited(readers_least: &str, writers_most: &str) -> String {
    let e = edits(readers_least, writers_most);
    let refs: Vec<(&str, &str, &str)> = e.iter().map(|(f, a, b)| (*f, a.as_str(), b.as_str())).collect();
    edited_example(&refs)
}

#[test]
fn bounds_above_two_to_the_fifty_three_hold_together() {
    let root = edited(BIG, BIG);
    let out = check(&root);
    assert_eq!(out.count(RULE), 0, "{}", out.stdout);
    assert!(out.ok, "{}", out.stdout);
    // And they reach the resolved deployment as written.
    let run = compile(std::path::Path::new(&root).join("deployments/chat-b-pd"));
    assert!(run.ok(), "{}", run.stderr);
    let json = run.json();
    let readers = json["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "readers")
        .expect("readers");
    assert_eq!(readers["replicas"]["at-least"].as_u64(), Some(9_007_199_254_740_993), "{readers}");
}

#[test]
fn bounds_a_count_apart_above_two_to_the_fifty_three_are_refused() {
    // Readers at least 2^53 + 1, at most as many as writers, writers at most
    // 2^53: one member short, which a double cannot see.
    let out = check(edited(BIG, "9007199254740992"));
    assert!(out.told.iter().any(|(s, r)| s == "error" && r == RULE), "{}", out.stdout);
    assert!(out.stdout.contains("'readers' runs at least 9007199254740993"), "{}", out.stdout);
}
