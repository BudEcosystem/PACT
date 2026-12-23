//! **Describe honesty for AIBrix** (plan §5.3, §11): `describe()` names
//! every slot the renderer writes, and refuses a record that lacks one,
//! naming it; every slot a render of the worked catalogue uses is one the
//! record (or its substrate) lists and `describe()` names; and every slot the
//! record lists is written by some render (no dead citation). Every place
//! the record writes cites where it was read in the AIBrix sources.
//!
//! Mutations, measured (each made, seen to fail the test named, and undone):
//! - `role-drain-timeout` dropped from `SLOTS` →
//!   `every_slot_a_render_uses_is_described_and_every_described_slot_is_used`;
//! - `describe()` returning `Ok` without looking at the record →
//!   `a_record_lacking_a_slot_is_refused_by_describe_naming_it`;
//! - a slot's `read-from:` written as a local path →
//!   `every_place_the_record_writes_cites_the_aibrix_sources`.

mod support;

use std::collections::BTreeSet;

use pact_render::record::CANNOT_CARRY;
use pact_render::targets::aibrix::{Aibrix, OBJECT, SLOTS};
use pact_render::{Mode, Renderer, TargetRecord};
use support::*;

fn record_text() -> String {
    std::fs::read_to_string(repo().join("examples/serving/records/render-targets/aibrix.yaml")).unwrap()
}

#[test]
fn every_slot_a_render_uses_is_described_and_every_described_slot_is_used() {
    let c = example();
    let record = TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "aibrix").unwrap();
    let described = Aibrix.describe(&record).expect("the worked record describes");
    assert_eq!(described.slots, SLOTS.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(described.objects, [OBJECT]);
    let listed: BTreeSet<String> = record.slots.keys().cloned().collect();
    assert_eq!(listed, described.slots.iter().cloned().collect(), "the record lists exactly what the renderer writes");
    let mut used = BTreeSet::new();
    let names: Vec<String> = c.catalogue().deployments().unwrap().keys().cloned().collect();
    for d in names {
        let (rd, lock) = compile(&c, &d);
        for mode in [Mode::Native, Mode::Staged] {
            let set = render(&rd, &lock, &[request("aibrix", &Aibrix, record.clone(), Some(mode))], &every_piece());
            for s in &set.targets[0].slots_used {
                let (who, slot) = s.split_once(':').unwrap();
                match who {
                    "aibrix" => assert!(described.slots.iter().any(|x| x == slot), "{d}: wrote {slot}, which describe() does not name"),
                    "kubernetes" => {}
                    other => panic!("{d}: wrote through a record it does not name: {other}"),
                }
                used.insert(slot.to_string());
            }
        }
    }
    for s in &described.slots {
        assert!(used.contains(s), "slot {s} is cited and no render of the worked catalogue writes it");
    }
}

#[test]
fn a_record_lacking_a_slot_is_refused_by_describe_naming_it() {
    let text = record_text().replace("  role-template:\n", "  not-a-slot:\n");
    let record = record("aibrix", &text);
    let refused = Aibrix.describe(&record).expect_err("a record without role-template");
    assert!(refused.iter().any(|r| r.rule == CANNOT_CARRY && r.fact.contains("'role-template'")), "{refused:#?}");
}

#[test]
fn every_place_the_record_writes_cites_the_aibrix_sources() {
    let record = record("aibrix", &record_text());
    let mut citations: Vec<(String, String)> = Vec::new();
    for (k, o) in &record.objects {
        citations.push((format!("objects.{k}"), o.read_from.clone()));
    }
    for (k, alts) in &record.slots {
        for a in alts {
            citations.push((format!("slots.{k}"), a.read_from.clone()));
        }
    }
    for c in &record.co_writers {
        citations.push((format!("co-writers.{}", c.name), c.read_from.clone()));
    }
    for (k, l) in &record.limits {
        citations.push((format!("limits.{k}"), l.read_from.clone()));
    }
    for (k, s) in &record.supplies {
        citations.push((format!("supplies.{k}"), s.read_from.clone()));
    }
    assert!(!citations.is_empty());
    for (what, from) in citations {
        let rest = from.strip_prefix("read from aibrix ").unwrap_or_else(|| panic!("{what}: `{from}` is not read from the AIBrix sources"));
        let (file, lines) = rest.rsplit_once(':').unwrap_or_else(|| panic!("{what}: `{from}` names no line"));
        assert!(!file.starts_with('/') && !file.contains(".."), "{what}: `{file}` is a project-relative file");
        assert!(lines.split('-').all(|n| n.parse::<u32>().is_ok()), "{what}: `{lines}` are lines");
    }
}
