//! **A consumer refuses an IR or an op it does not read** (docs/102 §7
//! preamble: "a consumer that meets an IR version or op its `describe` does
//! not list refuses the revision"; plan §2.3 "Versions", §5; slice S1).
//!
//! The IR states its version and every op namespace it uses at its version:
//! `serving` and `agent` from `spec/serving-ir.yaml`, and `plugin:<record>`
//! at the record's `ops-version:` (the version of the ops it adds; 1 when it
//! says none — never its build's version) for a node whose op a plugin
//! provides. A consumer reads every plugin namespace its catalogue's records
//! register (`Reads::with_plugins`). `ir::admit` refuses
//! (`ir/an-ir-this-consumer-does-not-read`) an IR whose version, or one of
//! whose namespaces (or a namespace's version), the consumer does not read;
//! the consumer that lists them reads it. `pact ir --into` admits a cached
//! artefact before it compares it (held in
//! `the_ir_is_a_compiled_artefact_keyed_by_spec_and_lock`).
//!
//! Mutations, measured (in `build/lower.rs`): not stating a plugin's
//! namespace in `ir.versions` (the `insert` taken out) fails the version
//! assertion (`admit` would still refuse: the foundation reads node
//! namespaces too); stating it at the build's leading number (as it was)
//! fails it as well; `Reads::with_plugins` not reading the catalogue's
//! records fails the last assertion.

mod pact_ir_support;
mod serving_support;

use pact_ir::ir::{AN_IR_THIS_CONSUMER_DOES_NOT_READ, IR_VERSION, Reads, admit};
use serving_support::{copy_tree, fresh};

#[test]
fn a_plugin_op_is_read_only_by_a_consumer_that_lists_its_namespace() {
    let c = pact_ir_support::checked(&pact_ir_support::ir_tree(fresh, copy_tree));
    let b = pact_ir_support::one(&c, "ir-plugin");
    let ir = &b.ir;
    assert_eq!(ir.versions.ir, IR_VERSION);
    assert_eq!(ir.versions.namespaces.get("plugin:ir-ahead"), Some(&3), "the plugin record's ops-version 3, never its build 2.1");
    assert!(ir.nodes.iter().any(|n| n.op == "plugin:ir-ahead/decode-ahead" && n.namespace == "plugin:ir-ahead"));

    // A consumer of this build that lists only what the table writes.
    let plain = Reads::current("a walker");
    let said = admit(ir, &plain);
    assert_eq!(said.len(), 1, "{said:#?}");
    assert_eq!(said[0].rule, AN_IR_THIS_CONSUMER_DOES_NOT_READ);
    assert_eq!(said[0].path.as_deref(), Some("plugin:ir-ahead"));
    assert!(said[0].message().contains("a walker"), "{}", said[0].message());

    // One that lists the plugin at its version reads it.
    let mut reads = Reads::current("a walker");
    reads.namespaces.insert("plugin:ir-ahead".into(), 3);
    assert!(admit(ir, &reads).is_empty());
    // At another version, it does not.
    reads.namespaces.insert("plugin:ir-ahead".into(), 2);
    assert_eq!(admit(ir, &reads).len(), 1);
    // Nor at another IR version.
    let mut later = Reads::current("a walker");
    later.namespaces.insert("plugin:ir-ahead".into(), 3);
    later.ir = IR_VERSION + 1;
    assert_eq!(admit(ir, &later).len(), 1);

    // A consumer of the catalogue reads every plugin namespace its records
    // register, at its ops-version.
    assert!(admit(ir, &Reads::with_plugins("pact propose", &c.catalogue())).is_empty());

    // An IR with no plugin op is read by every consumer of this build.
    let plain_ir = pact_ir_support::one(&c, "chat-a").ir;
    assert!(admit(&plain_ir, &plain).is_empty());
}
