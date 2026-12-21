//! **Every field has a reader, an `unrendered` entry or a refusal, on every
//! target** (docs/102 §14 phase 2's fixture, §6.3; plan §5.4 rule 3).
//!
//! The hole. A renderer writes the fields it knows and says nothing of the
//! rest, and a field nobody mentions is a field the target fills with its own
//! default: the render looks complete and serves something the deployment
//! never said. The harness completes every render so each row of the fields
//! table comes out exactly one way.
//!
//! What is held, through the `pact` binary: for every deployment of the
//! worked catalogue (with the edge-case overlay) and every render-target
//! record it holds, each path of `pact compile`'s fields table comes out of
//! `pact render` exactly once — consumed by the compiler, read by the target,
//! listed `unrendered`, listed `carried-by` a piece, or refused. A refusal is
//! the field's outcome even when the renderer had marked it before refusing
//! (a never field listed unrendered is turned into a refusal by the harness),
//! so a refused field counts once.
//!
//! Mutation, measured (on a copy of the tree): the harness's completion of
//! fields no target spoke for skipped (`crates/pact-render/src/harness.rs`,
//! fn `cover`, every field taken as already said) leaves fields with no
//! entry, and `every_field_comes_out_once_on_every_target` fails naming
//! them.

mod render_support;
mod serving_support;

use render_support::*;

#[test]
fn every_field_comes_out_once_on_every_target() {
    let root = overlay();
    let ts = targets(&root);
    assert!(ts.len() >= 2, "the catalogue holds the render-target records: {ts:?}");
    let compiled: std::collections::BTreeMap<String, Compiled> =
        deployments(&root).into_iter().map(|d| (d.clone(), compile(&root, &d))).collect();
    let mut wrong = Vec::new();
    let mut seen = 0;
    for r in sweep(&root) {
        let c = &compiled[&r.deployment];
        assert!(!c.fields.is_empty(), "{} has an empty fields table", r.deployment);
        for f in &c.fields {
            seen += 1;
            if let Err(e) = covered_once(f, &r) {
                wrong.push(format!("{}: {e}", r.label()));
            }
        }
    }
    assert!(seen > 1000, "only {seen} (field, target) pairs were held: the sweep read too little");
    assert!(wrong.is_empty(), "{} field(s) not covered exactly once:\n{}", wrong.len(), wrong.join("\n"));
}

/// The fields table is the one `pact render` is held to: a field the table
/// has is never missing from what the harness accounts for, so the sweep
/// above cannot pass by reading a shorter list than the compiler wrote.
#[test]
fn the_fields_table_names_every_written_and_every_absent_never_field() {
    let root = overlay();
    let c = compile(&root, "chat-b-pd");
    let paths: Vec<&str> = c.fields.iter().map(|f| f.path.as_str()).collect();
    for p in ["pools.readers.engine", "route.when-the-picker-is-down", "hand-offs.kv.on-failure", "keeps.conversations.kept-apart-by"] {
        assert!(paths.contains(&p), "{p} is missing from the fields table: {paths:?}");
    }
    assert!(
        c.fields.iter().any(|f| f.never && f.origin == "absent-means"),
        "a never field the deployment did not write is in the table with its absent-means value"
    );
}
