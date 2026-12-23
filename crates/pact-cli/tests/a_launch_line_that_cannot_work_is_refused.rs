//! **An engine or target record that says how a line reaches the engine in a
//! way nothing could do is refused where it is written** (docs/102 §4.5):
//! a setting written two ways, a file with two formats or no whole path, a
//! reference where nothing fills it in, a health question with no address to
//! ask, and a clash that names nothing — or, being real, is not avoided.
//!
//! Each case is one change to `examples/serving`, which is clean.

mod serving_support;

use serving_support::*;

const A: &str = "engines/token-engine-a.yaml";
const B: &str = "engines/token-engine-b.yaml";
const CHAT_A: &str = "deployments/chat-a/deployment.yaml";
const TWO_WAYS: &str = "serving/a-setting-written-two-ways";
const OUTSIDE: &str = "serving/a-launch-variable-outside-the-kernel";
const FLAG: &str = "    name: --max-running-requests\n    into: flag\n";

fn refused(edits: &[(&str, &str, &str)], rule: &str) {
    let said = check(edited_example(edits));
    assert!(!said.ok && said.count(rule) > 0, "{edits:?} is not refused under {rule}:\n{}", said.stdout);
}

#[test]
fn a_setting_reaches_the_engine_one_way() {
    refused(&[(A, FLAG, "    name: --max-running-requests\n    writes: {\"128\": [--busy]}\n")], TWO_WAYS);
    refused(&[(A, FLAG, "    values: [\"128\", \"64\"]\n    writes: {\"128\": [--busy]}\n")], TWO_WAYS);
    refused(&[(A, FLAG, "    name: --max-running-requests\n    into: flag\n    format: json\n")], TWO_WAYS);
    refused(&[(A, FLAG, "    name: most\n    into: file\n    in: engine.yaml\n")], TWO_WAYS);
    assert_clean(&check(edited_example(&[(A, FLAG, "    values: [\"128\", \"64\"]\n    writes: {\"128\": [--busy], \"64\": []}\n")])));
    // A value nothing is written for is no value of the setting.
    refused(&[(A, FLAG, "    writes: {\"64\": []}\n")], "serving/an-engine-that-cannot");
}

#[test]
fn one_file_has_one_format() {
    let file = |format: &str| format!("    name: most\n    into: file\n    in: /etc/engine/config\n    format: {format}\n");
    let wait = "    name: --batch-wait-ms\n    into: flag\n";
    let (json, toml) = (file("json"), file("toml"));
    refused(&[(A, FLAG, &json), (A, wait, &toml)], TWO_WAYS);
    assert_clean(&check(edited_example(&[(A, FLAG, &json), (A, wait, &json)])));
}

#[test]
fn a_reference_is_written_where_something_fills_it_in() {
    let leader = "leader: [serve, model.name,";
    for given in ["tier.holds", "adapter.name", "speaks.template", "\"secret:engine/key\""] {
        refused(&[(A, leader, &format!("leader: [serve, {given}, model.name,"))], OUTSIDE);
    }
    refused(&[(A, "env:\n", "env:\n  KEY: \"secret:engine\"\n")], OUTSIDE);
    refused(&[(B, "[--host-cache-gib, tier.holds]", "[--host-cache-gib, tier.size]")], OUTSIDE);
    refused(&[(A, "arguments: [--tool-calls, json]", "arguments: [--tool-calls, \"var:nothing\"]")], OUTSIDE);
    assert_clean(&check(edited_example(&[(A, "env:\n", "env:\n  KEY: \"secret:engine/key\"\n")])));
}

#[test]
fn a_health_question_has_an_address_or_a_port_that_answers_without() {
    let asked = "  ready: {path: /ready, port: api}";
    refused(&[(A, asked, "  ready: {port: api}")], "serving/a-health-question-nothing-can-ask");
    assert_clean(&check(edited_example(&[
        (A, asked, "  ready: {port: coordination}"),
        (A, "{number: 29500, serves: [control]}", "{number: 29500, serves: [control], protocol: grpc}"),
    ])));
}

#[test]
fn a_clash_is_held_to_the_value_it_names_and_to_a_name_that_exists() {
    let token = "    bound-at: start\n  batch.max-wait:";
    let clash = |with: &str| format!("    bound-at: start\n    cannot-combine: [{with}]\n  batch.max-wait:");
    let waits = (CHAT_A, "      batch.max-running: \"128\"\n", "      batch.max-running: \"128\"\n      batch.max-wait: \"20\"\n");
    let at_20 = clash("settings.batch.max-wait=20");
    refused(&[(A, token, &at_20), waits], "serving/an-engine-that-cannot");
    let at_5 = clash("settings.batch.max-wait=5");
    assert_clean(&check(edited_example(&[(A, token, &at_5), waits])));
    let wrong = clash("settings.batch.max-wate");
    refused(&[(A, token, &wrong)], "serving/a-name-for-nothing");
}

/// A pool with no room for the longest request it expects cannot serve it.
#[test]
fn a_pool_has_room_for_one_of_its_longest_requests() {
    let kv = "    kv:\n      source: the engine's manual, how much each device sets aside for its cache (illustrative)\n      amount: 8 GB\n      per: device\n      lives-on: device\n";
    let keeps = "    in-place: yes\nprecisions:";
    let each = |amount: &str| format!("    in-place: yes\n    per-token: {amount}\nprecisions:");
    let (large, small) = (each("16 MB"), each("1 MB"));
    // 4000 tokens in and 1000 out, at 16 MB each, are the whole 80 GB device.
    let said = check(edited_example(&[(A, kv, ""), (A, keeps, &large)]));
    assert_refused(&said, "loader/a-unit-that-cannot-hold-its-model");
    assert!(said.stdout.contains("'kv' of one request (5000 tokens × 16 MB) 80 GB"), "{}", said.stdout);
    assert_clean(&check(edited_example(&[(A, kv, ""), (A, keeps, &small)])));
    // Memory set aside for the cache already is not counted twice.
    assert_clean(&check(edited_example(&[(A, keeps, &large)])));
}
