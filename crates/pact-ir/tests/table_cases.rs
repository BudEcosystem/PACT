//! What the optimiser reads from `spec/serving-ir.yaml` is one answer in every
//! port: every case of `tests/conformance/serving-tables.json` asked of that
//! table is replayed here, through `ir::spec_row`, `ir::ceilings`,
//! `ir::worth_it_over_default`, `optimise::held_until`, `optimise::target_of`
//! and `optimise::may_auto_accept`. The Python and TypeScript ports replay the same
//! file (`adapters/python/tests/test_every_port_reads_the_planner_tables.py`).
//!
//! The first-written rule between two rows of one length is not reached by the
//! shipped table, which `no_two_rows_of_one_length_read_one_path` holds, so
//! only the ports, which take a table as an argument, test it.
//!
//! Mutations, measured on the source: taking the shortest matching row in
//! `spec_row`, and dropping the cap in `held_until`, each fail it.

use std::collections::BTreeMap;

use pact_ir::ir::{self, Key, Level};
use pact_ir::optimise::{Ledger, LedgerEntry, MergedBy, Proposal, held_until, may_auto_accept, target_of};
use pact_ir::rewrite::{Into, Patch};
use serde_json::{Value, json};

fn cases() -> Vec<Value> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/conformance/serving-tables.json");
    let held: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    held["cases"].as_array().unwrap().clone()
}

/// How long a patch turned down `attempts` times is held back: a ledger that
/// says so at time 0, asked at time 0.
fn wait_after(attempts: u32) -> Value {
    let patch = Patch::new(Into::Deployment, "chat", json!({}));
    let base = Key { spec: "sha256:1".into(), lock: Some("sha256:2".into()), inputs: None };
    let ledger = Ledger {
        entries: vec![LedgerEntry {
            base: base.text(),
            patch: patch.digest.clone(),
            load: "unstated".into(),
            outcome: "rejected".into(),
            at: 0,
            attempts,
        }],
    };
    let proposal = Proposal {
        id: String::new(),
        candidate: String::new(),
        rewrite: String::new(),
        level: Level::L3,
        patch,
        base,
        predicted: Vec::new(),
        fidelity: String::new(),
        assumes: Vec::new(),
        merged_by: MergedBy::PlatformTeam,
        auto_accept: false,
        rank: 1,
        worth: None,
    };
    json!(held_until(&ledger, &proposal, "unstated", 0))
}

fn level(word: &Value) -> Level {
    let levels = [Level::O, Level::L0, Level::L1, Level::L2, Level::L3, Level::L4, Level::L5, Level::L6];
    levels.into_iter().find(|l| *word == l.word()).unwrap_or_else(|| panic!("no level is called {word}"))
}

fn into(word: &Value) -> Into {
    let targets = [Into::Binding, Into::Workspace, Into::Deployment, Into::Record];
    targets.into_iter().find(|i| *word == i.word()).unwrap_or_else(|| panic!("nothing is patched into {word}"))
}

#[test]
fn every_case_of_the_ir_table_is_answered_here_too() {
    let mut asked: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for c in cases() {
        let (decider, case) = (c["decider"].as_str().unwrap(), &c["case"]);
        let got = match decider {
            "ir-row" => json!({"spec": ir::spec_row(case["path"].as_str().unwrap()).map(|r| r.spec)}),
            "ceiling" => json!({"reads": ir::ceilings().get(case["word"].as_str().unwrap())}),
            "backoff" => {
                let written = &case["attempts"];
                let attempts = written.as_str().map_or_else(|| written.as_u64().unwrap(), |t| t.parse().unwrap());
                json!({"seconds": wait_after(u32::try_from(attempts).unwrap())})
            }
            "worth-it-over" => json!({"share": ir::worth_it_over_default()}),
            "proposal-target" => {
                let (level, into) = (level(&case["level"]), into(&case["into"]));
                json!({
                    "merged-by": target_of(level, into).word(),
                    "auto-accept": if may_auto_accept(level, into) { "tuned-and-free" } else { "no" },
                })
            }
            // `crates/pact-control/tests/table_cases.rs` refuses a decider
            // neither crate knows.
            _ => continue,
        };
        assert_eq!(case["table"], "ir", "this crate reads the table compiled into it: {c:#}");
        *asked.entry(decider.to_string()).or_default() += 1;
        if got != c["expect"] {
            wrong.push(format!("{decider}, {}: expected {}, got {got}", c["name"], c["expect"]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(asked.keys().map(String::as_str).collect::<Vec<_>>(), ["backoff", "ceiling", "ir-row", "proposal-target", "worth-it-over"], "each decider has a case");
}

/// Mutation, measured: a second row `{spec: "*.x", …}` in a copy of the table
/// meets `pools.*` at `pools.x` and fails this.
#[test]
fn no_two_rows_of_one_length_read_one_path() {
    let rows = ir::spec_to_ir();
    for (i, a) in rows.iter().enumerate() {
        for b in rows.iter().skip(i + 1).filter(|b| b.len() == a.len()) {
            let meet = a.spec.split('.').zip(b.spec.split('.')).all(|(x, y)| x == y || x == "*" || y == "*");
            assert!(!meet, "`{}` and `{}` read one path at one length: give the ports and Rust a shared case for it", a.spec, b.spec);
        }
    }
}

/// Who merges a proposal, as the ports' test of the same name writes it out.
/// When one may land without a person is held by the shared cases above, and
/// here as each row is written.
///
/// Mutation, measured: finding the row by its level alone gives an L2 patch of
/// a record to the field's owner and fails this.
#[test]
fn who_merges_a_proposal_at_each_level() {
    for (level, into, by) in [
        (Level::L0, Into::Binding, "agent-owner"),
        (Level::L3, Into::Binding, "agent-owner"),
        (Level::L1, Into::Workspace, "agent-owner"),
        (Level::L6, Into::Workspace, "agent-owner"),
        (Level::L0, Into::Deployment, "field-owner"),
        (Level::L2, Into::Deployment, "field-owner"),
        (Level::L3, Into::Deployment, "field-owner"),
        (Level::L4, Into::Deployment, "platform-team"),
        (Level::L6, Into::Deployment, "platform-team"),
        (Level::O, Into::Deployment, "field-owner"),
        (Level::L2, Into::Record, "platform-team"),
        (Level::L5, Into::Record, "platform-team"),
    ] {
        assert_eq!(target_of(level, into).word(), by, "{} into {}", level.word(), into.word());
    }
    let auto: Vec<(Vec<&str>, String)> =
        ir::proposal_targets().iter().map(|r| (r.levels.iter().map(|l| l.word()).collect(), r.auto_accept.clone())).collect();
    assert_eq!(
        auto,
        [
            (vec!["L0", "L1"], "no".to_string()),
            (vec!["L2", "L3"], "tuned-and-free".to_string()),
            (vec!["L4"], "tuned-and-free".to_string()),
            (vec!["L5", "L6"], "tuned-and-free".to_string()),
        ]
    );
}

/// `ir-version:` in the table is the version this build writes. `IR_VERSION`
/// repeats it as a constant and nothing else reads the line, so this is what
/// keeps the two from parting.
#[test]
fn the_tables_version_is_the_one_this_build_writes() {
    let written = ir::table().unwrap().to_json()["ir-version"].as_u64();
    assert_eq!(written, Some(u64::from(ir::IR_VERSION)));
}
