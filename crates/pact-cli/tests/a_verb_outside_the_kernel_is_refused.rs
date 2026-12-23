//! The engine agent's verbs are a closed kernel, `spec/kernel.yaml`
//! `kernels.verbs` (docs/102 §4.6, §6.4): a verb an engine record lists — or
//! an engine plugin adds under `tokens.verbs` — outside it is refused
//! (`serving/a-verb-outside-the-kernel`). And a change may name a verb only
//! when the record says what must hold first, what pre-empting it leaves,
//! what the unit does when its lease runs out, and every field its call's
//! shape needs (`serving/a-verb-with-unsaid-semantics`); `reversible` left
//! out reads as no and is not refused.
//!
//! Mutation, measured: reading the kernel from `members` alone (dropping
//! `proposed`) fails `the_fixture_is_clean` (the fixture writes proposed
//! words such as `adapters.load`) and three more; skipping engine-plugin records fails
//! `a_plugin_verb_outside_the_kernel_is_refused`; dropping `on-lease-expiry`
//! from the required semantics fails
//! `a_change_naming_a_verb_with_unsaid_semantics_is_refused`; not reading
//! the call's fields fails `a_call_missing_what_its_shape_needs_is_refused`;
//! requiring `reversible` fails `reversible_left_out_reads_as_no`.

mod serving_support;

use serving_support::*;

const OUTSIDE: &str = "serving/a-verb-outside-the-kernel";
const UNSAID: &str = "serving/a-verb-with-unsaid-semantics";
const ENGINE: &str = "engines/agent-engine.yaml";

#[test]
fn the_fixture_is_clean() {
    assert_clean(&check(tree("serving-agent")));
}

#[test]
fn an_engine_verb_outside_the_kernel_is_refused() {
    let p = edited("serving-agent", ENGINE, "  scale:\n", "  grow:\n");
    let o = check(&p);
    assert_refused(&o, OUTSIDE);
    assert_eq!(o.count(OUTSIDE), 1, "{}", o.stdout);
    assert!(o.stdout.contains("'grow'") && o.stdout.contains("agent-engine.yaml"), "{}", o.stdout);
}

#[test]
fn a_plugin_verb_outside_the_kernel_is_refused() {
    let p = edited("serving-agent", "catalog.yaml", "version: 1\n", "version: 1\n");
    let dir = std::path::Path::new(&p).join("records/engine-plugins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("hot-swap.yaml"),
        "description: A plugin that adds a verb.\nbuild: {version: \"0.1\"}\nversions:\n  - {engine: agent-engine, range: \">=2.0\"}\n\
         tokens:\n  verbs:\n    swap-everything:\n      source: the plugin's readme\n      needs-first: []\n      \
         if-pre-empted: poison-unit\n      on-lease-expiry: hold\n",
    )
    .unwrap();
    let o = check(&p);
    assert_refused(&o, OUTSIDE);
    assert!(o.stdout.contains("engine plugin 'hot-swap'") && o.stdout.contains("'swap-everything'"), "{}", o.stdout);
}

#[test]
fn a_change_naming_a_verb_with_unsaid_semantics_is_refused() {
    let p = edited(
        "serving-agent",
        ENGINE,
        "    needs-first: [drained]\n    if-pre-empted: completes\n    on-lease-expiry: hold\n",
        "    if-pre-empted: completes\n",
    );
    let o = check(&p);
    assert_refused(&o, UNSAID);
    assert_eq!(o.count(UNSAID), 1, "{}", o.stdout);
    assert!(o.stdout.contains("does: replace"), "{}", o.stdout);
    assert!(o.stdout.contains("`needs-first`, `on-lease-expiry`"), "{}", o.stdout);
}

#[test]
fn a_verb_no_change_names_may_leave_its_semantics_unsaid() {
    let p = edited(
        "serving-agent",
        ENGINE,
        "    call: {shape: signal, signal: USR2}\n    needs-first: []\n    if-pre-empted: abort-safe\n    on-lease-expiry: resume\n",
        "    call: {shape: signal, signal: USR2}\n",
    );
    assert_clean(&check(&p));
}

#[test]
fn a_call_missing_what_its_shape_needs_is_refused() {
    let p = edited("serving-agent", ENGINE, "      method: POST\n      path: /adapters\n", "      method: POST\n");
    let o = check(&p);
    assert_refused(&o, UNSAID);
    assert!(o.stdout.contains("`call.path`") && o.stdout.contains("does: adapters.load"), "{}", o.stdout);
}

#[test]
fn reversible_left_out_reads_as_no() {
    let p = edited("serving-agent", ENGINE, "    on-lease-expiry: hold\n    reversible: yes\n    costs:\n      unit-down-for", "    on-lease-expiry: hold\n    costs:\n      unit-down-for");
    assert_clean(&check(&p));
}
