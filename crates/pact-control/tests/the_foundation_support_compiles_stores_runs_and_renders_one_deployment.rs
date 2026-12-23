//! The test support every phase-3/4 slice builds on works on the worked
//! catalogue: `chat-b-pd` loads, compiles, is stored as a running revision,
//! runs at its floors in an observed state that reads back through the
//! strict reader, and renders.
//!
//! Mutation, measured: `running` leaving out the lock's `needs` as the
//! control plane fails `running_reads_back_through_the_strict_reader`;
//! `overlay` applying no edit fails `an_overlay_is_a_copy_with_edits`.

mod support;

use pact_control::observed;
use support::*;

#[test]
fn chat_b_pd_compiles_with_the_lock_it_needs() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-b-pd");
    assert_eq!(rd.deployment, "chat-b-pd");
    assert!(!rd.pools.is_empty());
    assert_eq!(lock.needs.get("walker-ir").map(String::as_str), Some("2"));
    let s = stored(&rd, &lock);
    assert_eq!(s.short, lock.short());
    assert!(!s.fields().is_empty(), "the stored revision reads its fields table");
    assert!(!s.pools().is_empty());
    assert!(!s.works_answers().is_empty());
}

#[test]
fn running_reads_back_through_the_strict_reader() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-b-pd");
    let o = running(&rd, &lock, &[("accelerator", 4, 16)]);
    assert_eq!(o.slice.units.len(), rd.pools.len());
    assert!(o.slice.units.iter().all(|u| u.revision.as_deref() == Some(lock.short().as_str()) && u.generation == Some(1)));
    assert_eq!(o.control_plane, lock.needs);
    let again = observed::read(&observed::to_json(&o).to_string(), "o.json").unwrap_or_else(|d| panic!("{d:?}"));
    assert_eq!(again, o);
}

#[test]
fn chat_b_pd_renders_on_a_target_of_the_catalogue() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-b-pd");
    let set = render(&rd, &lock, &c, &["lws"]);
    assert_eq!(set.deployment, "chat-b-pd");
    assert_eq!(set.targets.len(), 1);
    assert_eq!(set.revision, lock.short());
}

#[test]
fn an_overlay_is_a_copy_with_edits() {
    let root = overlay("", &[("deployments/chat-b-pd/deployment.yaml", "", "cluster: site-a\n"), ("notes/x.txt", "", "x")]);
    assert!(root.join("catalog.yaml").is_file());
    assert_eq!(std::fs::read_to_string(root.join("deployments/chat-b-pd/deployment.yaml")).unwrap(), "cluster: site-a\n");
    assert!(root.join("notes/x.txt").is_file());
    let tree = overlay("serving-records", &[]);
    assert!(tree.join("deployments/chat-split/deployment.yaml").is_file(), "the tree is laid over the copy");
    let fresh_dir = fresh("smoke");
    assert!(fresh_dir.is_dir() && std::fs::read_dir(&fresh_dir).unwrap().next().is_none());
}
