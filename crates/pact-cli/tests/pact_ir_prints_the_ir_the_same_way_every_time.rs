//! **`pact ir` prints the IR the same way every time** (plan §2.4, §4.1;
//! slice S1; replaces the foundation's `pact_ir_is_not_built_yet`).
//!
//! - The usage names `pact ir`; it runs on a deployment's folder.
//! - Text: a head line with the key and digest, one line per level holding
//!   nodes (status, count, nodes per op), the hyperedges by kind, the
//!   lowerings, choices and refusals; `--level` adds that level's nodes, one
//!   per line. Twice, byte for byte.
//! - `--json`: the whole IR, its digest the IR's own; with `--level` only
//!   that level's nodes. Twice, byte for byte; keys in their declared order.
//! - Misuse exits 2 and reads nothing: a catalogue in place of a deployment,
//!   a level that is none, a workspace without its trace.
//! - An input that does not read refuses the run (exit 1): a profile in
//!   another format.
//!
//! Mutations, measured (in `crates/pact-cli/src/serving/ir.rs`): `--level`
//! ignored under `--json` fails `the_json_is_the_ir_and_the_same_every_time`;
//! the text listing every node whatever the level fails
//! `the_text_summary_is_one_line_per_level`.

mod serving_support;

use serving_support::{example, ir, pact};

fn chat_b() -> std::path::PathBuf {
    example().join("deployments/chat-b-pd")
}

#[test]
fn the_usage_names_pact_ir() {
    let usage = pact().arg("help").output().expect("runs");
    assert!(String::from_utf8_lossy(&usage.stdout).contains("    pact ir <"), "the usage names `pact ir`");
}

#[test]
fn the_text_summary_is_one_line_per_level() {
    let a = ir(chat_b(), &["--level", "L3"]);
    assert!(a.ok(), "{}", a.stderr);
    let b = ir(chat_b(), &["--level", "L3"]);
    assert_eq!(a.stdout, b.stdout, "twice, byte for byte");
    let lines: Vec<&str> = a.stdout.lines().collect();
    assert!(lines[0].starts_with("chat-b-pd: the optimiser IR, keyed by sha256:"), "{}", lines[0]);
    assert!(lines[0].contains("@sha256:") && lines[0].contains(", digest sha256:"), "{}", lines[0]);
    assert!(lines.iter().any(|l| l.starts_with("L2 (declared): ") && l.contains("flow.choose 3")), "{}", a.stdout);
    assert!(lines.iter().any(|l| l.starts_with("L3 (declared): ") && l.contains("actor.pool 2") && l.contains("flow.ask 2")), "{}", a.stdout);
    assert!(lines.iter().any(|l| l.starts_with("L4 (constrained): 2 node(s)")), "{}", a.stdout);
    assert!(lines.iter().any(|l| l.starts_with("R (probed): ")), "{}", a.stdout);
    assert!(lines.iter().any(|l| l.starts_with("hyperedges: ") && l.contains("control 1")), "{}", a.stdout);
    assert!(lines.iter().any(|l| l.starts_with("lowerings: ") && l.ends_with("refusals: 0")), "{}", a.stdout);
    assert!(lines.contains(&"  chat-b-pd#work/read-prompt flow.ask (prefill)"), "{}", a.stdout);
    assert!(!lines.iter().any(|l| l.starts_with("  chat-b-pd#route ")), "only the level asked for is listed");
    assert!(a.stderr.is_empty(), "{}", a.stderr);
}

#[test]
fn the_json_is_the_ir_and_the_same_every_time() {
    let a = ir(chat_b(), &["--json"]);
    let b = ir(chat_b(), &["--json"]);
    assert!(a.ok(), "{}", a.stderr);
    assert_eq!(a.stdout, b.stdout);
    let v = a.json();
    let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["versions", "key", "deployment", "digest", "nodes", "hyperedges", "lowerings", "choices", "refusals", "notes"]);
    let ids: Vec<&str> = v["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted, "nodes by id");
    let l4 = ir(chat_b(), &["--json", "--level", "L4"]).json();
    let levels: Vec<&str> = l4["nodes"].as_array().unwrap().iter().map(|n| n["level"].as_str().unwrap()).collect();
    assert_eq!(levels, vec!["L4", "L4"]);
    assert_eq!(l4["digest"], v["digest"], "the digest is the whole IR's");
}

#[test]
fn misuse_reads_nothing() {
    let catalogue = ir(example(), &[]);
    assert_eq!(catalogue.code, 2);
    assert_eq!(catalogue.count("cli/ir-needs-a-deployment"), 1, "{}", catalogue.stderr);
    let level = ir(chat_b(), &["--level", "L9"]);
    assert_eq!(level.code, 2);
    assert_eq!(level.count("cli/no-such-level"), 1);
    let half = ir(chat_b(), &["--workspace", "examples/refund-desk"]);
    assert_eq!(half.code, 2);
    assert_eq!(half.count("cli/ir-needs-a-workspace-and-its-trace"), 1);
    let target = ir(chat_b(), &["--target", "nowhere"]);
    assert_eq!(target.code, 2);
    assert_eq!(target.count("cli/no-such-target"), 1);
    for r in [&catalogue, &level, &half, &target] {
        assert!(r.stdout.is_empty(), "nothing on stdout: {}", r.stdout);
    }
}

#[test]
fn an_input_that_does_not_read_refuses_the_run() {
    let dir = serving_support::fresh("ir-profile");
    let file = dir.join("profile.yaml");
    std::fs::write(&file, "profile-version: 7\ndeployment: chat-b-pd\n").unwrap();
    let run = ir(chat_b(), &["--profile", file.to_str().unwrap()]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.count(pact_ir::profile::DOES_NOT_READ), 1, "{}", run.stderr);
    assert!(run.stdout.is_empty());
}
