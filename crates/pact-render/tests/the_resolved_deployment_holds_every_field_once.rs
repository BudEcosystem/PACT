//! **The resolved deployment** (plan §3): every leaf of the merged
//! deployment is a row of its fields table, with where it came from, when it
//! is bound and whether a target may leave it out; it compiles to the same
//! bytes from anywhere; and its pools' fit is the checker's own.
//!
//! The hole: a renderer is held to the fields table, so a leaf the table
//! drops is a field no target is ever asked about — the exact silence the
//! coverage rule exists to end.
//!
//! Mutations, measured:
//! - in `resolved/fields.rs`, `Ty::MapOf` entries not walked (the map written
//!   as one leaf): `every_leaf_of_every_example_is_a_row` fails;
//! - `Inherited::under` ignoring the field's own `unrendered-allowed:`:
//!   `allowances_and_bind_times_are_inherited_down_the_path` fails;
//! - `absent` returning at once: `a_never_field_left_out_is_a_row_with_its_absent_meaning`
//!   fails;
//! - `at_of` keeping the file as the loader named it:
//!   `a_deployment_compiles_to_the_same_bytes_from_anywhere` fails;
//! - in `hardware.rs`, `fit_on` ignoring `extra_terms`:
//!   `a_pools_fit_is_the_checkers_and_takes_more_terms` fails.

mod support;

use pact_doc::{Node, Value};
use pact_loader::hardware::{Term, Verdict, unit_fit};
use support::*;

/// The keyed lists of a deployment, exploded by key in the table.
const KEYED: [&str; 4] = ["route.then", "route.chooses-by", "route.rounds", "changes"];

/// Every place of `node`: maps walked, lists as one leaf.
fn places(node: &Node, at: &str, out: &mut Vec<String>) {
    match &node.value {
        Value::Map(m) if !m.is_empty() => {
            for (k, e) in m {
                let here = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
                places(&e.node, &here, out);
            }
        }
        _ => out.push(at.to_string()),
    }
}

#[test]
fn every_leaf_of_every_example_is_a_row() {
    let c = example();
    let names: Vec<String> = c.catalogue().deployments().unwrap().keys().cloned().collect();
    assert!(names.len() >= 10);
    for name in names {
        let m = merged(&c, &name);
        let (rd, _) = compile(&c, &name);
        let mut all = Vec::new();
        places(&m.node, "", &mut all);
        for p in all {
            if KEYED.contains(&p.as_str()) {
                continue;
            }
            assert!(rd.field(&p).is_some(), "{name}: {p} is a row");
        }
        for list in KEYED {
            let items = pact_loader::serving::at(&m.node, list).and_then(Node::as_list).unwrap_or(&[]);
            assert_eq!(
                rd.fields.iter().filter(|f| f.path.starts_with(&format!("{list}."))).map(|f| f.path.split('.').nth(list.matches('.').count() + 1).unwrap_or("").to_string()).collect::<std::collections::BTreeSet<_>>().len(),
                items.len(),
                "{name}: every item of {list} is addressed by its keys"
            );
        }
        let mut paths: Vec<&str> = rd.fields.iter().map(|f| f.path.as_str()).collect();
        let before = paths.len();
        paths.dedup();
        assert_eq!(paths.len(), before, "{name}: one row per path, sorted");
    }
}

#[test]
fn allowances_and_bind_times_are_inherited_down_the_path() {
    let (rd, _) = compile(&example(), "chat-b-pd");
    let f = |p: &str| rd.field(p).unwrap_or_else(|| panic!("{p}"));
    assert!(f("route.admits.memory-under").is_never(), "inherited from route.admits");
    assert!(f("hand-offs.kv.on-failure").is_never());
    assert!(f("route.then.read-prompt->write-answer.carries").is_never(), "inherited from route.then");
    assert!(!f("promises.first-reply-within").is_never());
    assert_eq!(f("replicas.pools.readers.at-least").bound_at, "live");
    assert_eq!(f("route.chooses-by.prefix-hit.weight").bound_at, "live");
    assert_eq!(f("pools.readers.engine").bound_at, "start");
    let kept = f("keeps.conversations.forgets.after");
    assert!(kept.decided.is_some(), "the decided entry keyed by this path");
    assert!(f("expects.turns.gap").consumed_by_compiler);
    assert!(!f("pools.readers.engine").consumed_by_compiler);
    assert_eq!(f("hand-offs.kv.carries").origin, "pd-split@2");
    assert_eq!(f("pools.readers.engine").origin, "deployment");
}

#[test]
fn a_never_field_left_out_is_a_row_with_its_absent_meaning() {
    let (rd, _) = compile(&example(), "chat-b-pd");
    let reload = rd.field("hand-offs.reload.on-failure").expect("the left-out policy is a row");
    assert_eq!(reload.value, serde_json::json!("fail"));
    assert_eq!(reload.origin, "absent-means");
    assert!(reload.at.is_none());
    let precision = rd.field("pools.readers.precision").unwrap();
    assert_eq!(precision.value, serde_json::json!("checkpoint"));
    assert_eq!(rd.field("pools.readers.unit.members").unwrap().value, serde_json::json!("one-member"));
    assert!(rd.field("work.read-prompt.answers").is_some());
}

#[test]
fn a_deployment_compiles_to_the_same_bytes_from_anywhere() {
    let here = compile(&example(), "chat-a").0.to_json().to_string();
    let copy = fresh("compile-anywhere");
    copy_tree(&repo().join("examples/serving"), &copy);
    let root = as_utf8(&copy.canonicalize().unwrap());
    let c = checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let there = compile(&c, "chat-a").0;
    assert_eq!(there.to_json().to_string(), here, "an absolute root changes nothing");
    for f in &there.fields {
        if let Some(at) = &f.at {
            assert!(at.starts_with("deployments/") || at.starts_with("packages/"), "{at} is catalogue-relative");
        }
    }
    let _ = std::fs::remove_dir_all(copy);
}

#[test]
fn every_list_is_sorted_by_id() {
    let (rd, _) = compile(&example(), "chat-b-pd");
    let sorted = |ids: Vec<&String>| ids.windows(2).all(|w| w[0] < w[1]);
    assert!(sorted(rd.works.iter().map(|w| &w.id).collect()));
    assert!(sorted(rd.pools.iter().map(|w| &w.id).collect()));
    assert!(sorted(rd.edges.iter().map(|w| &w.id).collect()));
    assert!(sorted(rd.route.choosers.iter().map(|w| &w.id).collect()));
    assert!(sorted(rd.cluster.machines.iter().map(|w| &w.id).collect()));
    let cut = rd.edges.iter().find(|e| e.family == "cut").unwrap();
    assert_eq!(cut.id, "chat-b-pd#edge/cut/pool.readers->pool.writers/kv");
    assert_eq!(cut.strength, "does", "may and does are one node");
    assert_eq!(cut.steps, [("read-prompt".to_string(), "write-answer".to_string())]);
    assert!(rd.pools.iter().all(|p| p.sig.starts_with("sha256:")));
}

#[test]
fn a_pools_fit_is_the_checkers_and_takes_more_terms() {
    let c = example();
    let m = merged(&c, "chat-b-pd");
    let fit = unit_fit(&c.catalogue(), &m, "readers", &[]).expect("readers fit somewhere");
    assert_eq!(fit.verdict(), Verdict::Fits);
    assert_eq!(fit.classes[0].class, "gpu-80g");
    let huge = Term {
        what: "the producer's work".into(),
        bytes: Some(10_000_000_000_000),
        on_host: false,
    };
    let more = unit_fit(&c.catalogue(), &m, "readers", &[huge]).unwrap();
    assert_eq!(more.verdict(), Verdict::Over);
    assert!(unit_fit(&c.catalogue(), &m, "no-such-pool", &[]).is_none());
}
