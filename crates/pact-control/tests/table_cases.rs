//! What a live change and the eval gate read from their tables is one answer
//! in every port: every case of `tests/conformance/serving-tables.json` asked
//! of `spec/serving-change.yaml` and `spec/serving-gate.yaml` is replayed here
//! through the doors the diff, drift, fencing and the gate use
//! (`ChangeTable`, `Table::need`). The Python and TypeScript ports replay the
//! same file (`adapters/python/tests/test_every_port_reads_the_planner_tables.py`),
//! and `crates/pact-ir/tests/table_cases.rs` the cases of `spec/serving-ir.yaml`.
//!
//! Mutations, measured on the source: reading `**` as one segment in
//! `matches_by`, and taking the last matching row of `classes:`, each fail it.

use std::collections::{BTreeMap, BTreeSet};

use pact_control::change::classes::ChangeTable;
use pact_control::gate::table::{Fact, Table};
use serde_json::{Value, json};

/// The cases of the file asked of one table, or of a table written out in the
/// case itself: `(name, decider, case, expect)`.
fn cases() -> Vec<(String, String, Value, Value)> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/conformance/serving-tables.json");
    let held: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    held["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let text = |key: &str| c[key].as_str().unwrap().to_string();
            (text("name"), text("decider"), c["case"].clone(), c["expect"].clone())
        })
        .collect()
}

/// What this crate answers to a case; `None` for a decider of another table.
fn decided(decider: &str, case: &Value) -> Option<Value> {
    let change = || match &case["table"] {
        Value::String(word) => {
            assert_eq!(word, "change", "{decider} is asked of the table of a live change");
            ChangeTable::compiled()
        }
        written => ChangeTable::from_json(written),
    };
    let path = || case["path"].as_str().unwrap();
    Some(match decider {
        "change-class" => json!({"is": change().class_of(path(), case["bound-at"].as_str().unwrap_or_default()).word()}),
        "topology" => json!({"is": change().is_topology(path())}),
        "platform-input" => json!({"is": change().is_platform_input(path())}),
        "diffed" => json!({"is": change().diffed(path())}),
        "drift-family" => {
            let (family, default) = change().family_of(path());
            json!({"family": family, "default": default.word()})
        }
        "writer" => json!({"is": change().writer_of(path(), case["how"].as_str())}),
        "gate-need" => {
            assert_eq!(case["table"], "gate");
            let facts: BTreeSet<Fact> = case["facts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| Fact::from_word(f.as_str().unwrap()).unwrap_or_else(|| panic!("{f} is no fact")))
                .collect();
            let (gate, dark, reasons) = Table::compiled().need(&facts);
            json!({"gate": gate.word(), "dark": dark, "reasons": reasons})
        }
        "minimum-cases" => {
            assert_eq!(case["table"], "gate");
            json!({"cases": Table::compiled().minimum_cases})
        }
        "ir-row" | "backoff" | "ceiling" | "worth-it-over" | "proposal-target" => return None,
        other => panic!("no table of `spec/serving-*.yaml` decides '{other}'"),
    })
}

#[test]
fn every_case_of_a_live_change_and_of_the_gate_is_answered_here_too() {
    let mut asked: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for (name, decider, case, expect) in cases() {
        let Some(got) = decided(&decider, &case) else { continue };
        *asked.entry(decider.clone()).or_default() += 1;
        if got != expect {
            wrong.push(format!("{decider}, {name}: expected {expect}, got {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(
        asked.keys().map(String::as_str).collect::<Vec<_>>(),
        ["change-class", "diffed", "drift-family", "gate-need", "minimum-cases", "platform-input", "topology", "writer"],
        "each decider has a case"
    );
}
