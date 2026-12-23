//! **A relation that fails is named** (docs/102 §5.3, §6.2).
//!
//! `must-hold:` is written in seven closed atoms over open facts: `same`,
//! `within`, `bounded`, `compatible`, `divides`, `at-least`, `listed`. Facts
//! are read where they are recorded — the model's row, the cluster's device
//! classes and levels, the engine's record, a compiled file's
//! `compiled-for`, the pool itself. Each atom that does not hold on a
//! deployment is `serving/a-must-hold-atom-failed`, naming the package, the
//! atom and the values it saw. A line that states other than one atom, or an
//! atom naming a role the package lacks, is refused on the package itself.
//!
//! The hole, measured before: `must-hold:` was declared and read by nothing,
//! so each of the edits below loaded clean.
//!
//! Mutation, measured: make `Bound::must_hold` in `serving/packages.rs` return
//! at once and every `..._fails` test here fails; replace the atom's name in
//! the message with a fixed word and every `..._fails` test fails again.

mod serving_support;

use serving_support::{Outcome, assert_refused, check, edited, edited_all};

const TREE: &str = "serving-five-packages";
const COMPOSITE: &str = "deployments/composite/deployment.yaml";
const RULE: &str = "serving/a-must-hold-atom-failed";

fn names(out: &Outcome, package: &str, atom: &str, saw: &str) {
    assert_refused(out, RULE);
    let said = format!("'{package}' must hold '{atom}', and on this deployment it does not:");
    assert!(out.stdout.contains(&said), "wanted {said:?} in:\n{}", out.stdout);
    assert!(out.stdout.contains(saw), "wanted {saw:?} in:\n{}", out.stdout);
}

#[test]
fn same_fails_across_two_models() {
    let copy = edited(
        TREE,
        COMPOSITE,
        "    models: [chat-model-a]\n    unit: {devices-per-pod: 2",
        "    models: [chat-model-b]\n    unit: {devices-per-pod: 2",
    );
    names(&check(&copy), "split@1", "same", "'bf16' for 'chat-model-a' on 'readers', 'fp8' for 'chat-model-b' on 'writers'");
}

#[test]
fn within_fails_outside_the_level() {
    let copy = edited(TREE, "packages/experts/1/package.yaml", "level: rack}", "level: node}");
    names(&check(&copy), "experts@1", "within", "'writers' is kept together at 'rack', which is not 'node'");
}

#[test]
fn bounded_fails_outside_its_bounds() {
    let copy = edited(TREE, COMPOSITE, "writers: {at-least: 1, at-most: 4", "writers: {at-least: 1, at-most: 16");
    names(&check(&copy), "split@1", "bounded", "from 0.063 to 4, outside [0.25, 4]");
}

#[test]
fn compatible_fails_on_another_build() {
    let copy = edited(TREE, "records/artefacts/graphs-a.yaml", "version: \"1.0\"", "version: \"2.0\"");
    names(&check(&copy), "graphs@1", "compatible", "compiled for version '2.0' where 'token-engine' is '1.0'");
}

#[test]
fn divides_fails_on_a_fact_it_does_not_divide() {
    // docs/102 §5.4 (3): the experts a pool spreads must divide evenly.
    let copy = edited(TREE, "catalog.yaml", "routed-experts: 256", "routed-experts: 255");
    names(
        &check(&copy),
        "experts@1",
        "divides",
        "'ep' is 2 on 'writers', and 2 does not divide 'model.routed-experts' of 'chat-model-a' on 'writers' (255)",
    );
}

#[test]
fn divides_reads_a_fact_of_the_device_class_too() {
    let copy = edited_all(
        TREE,
        &[
            ("packages/experts/1/package.yaml", "fact: model.routed-experts}", "fact: device.per-node}"),
            ("clusters/site-a/cluster.yaml", "per-node: 8", "per-node: 7"),
        ],
    );
    names(&check(&copy), "experts@1", "divides", "2 does not divide 'device.per-node' of 'gpu-80g' on 'writers' (7)");
}

#[test]
fn at_least_fails_below_its_fact() {
    let copy = edited(TREE, COMPOSITE, "devices-per-pod: 2", "devices-per-pod: 1");
    names(&check(&copy), "experts@1", "at-least", "'unit.devices-per-pod' on 'writers' is 1, below 'unit.parallel.ep'");
}

#[test]
fn listed_fails_when_the_engine_does_not_list_it() {
    let copy = edited(TREE, "engines/token-engine.yaml", "  drain:", "  drained:");
    names(&check(&copy), "split@1", "listed", "does not list 'verbs.drain'");
}

#[test]
fn each_failure_names_its_atom() {
    let copy = edited(TREE, "catalog.yaml", "routed-experts: 256", "routed-experts: 255");
    let out = check(&copy);
    for other in ["'same'", "'within'", "'bounded'", "'compatible'", "'at-least'", "'listed'"] {
        assert!(!out.stdout.contains(&format!("must hold {other}")), "{other}:\n{}", out.stdout);
    }
}

#[test]
fn a_line_with_two_atoms_is_refused_on_the_package() {
    let copy = edited(
        TREE,
        "packages/experts/1/package.yaml",
        "  - divides: {axis: ep, fact: model.routed-experts}",
        "  - divides: {axis: ep, fact: model.routed-experts}\n    within: {roles: [experts], level: rack}",
    );
    let out = check(&copy);
    assert_refused(&out, RULE);
    assert!(out.stdout.contains("states one relation, and this one states 'within' and 'divides'"), "{}", out.stdout);
}

#[test]
fn an_atom_naming_a_role_the_package_lacks_is_refused() {
    let copy = edited(TREE, "packages/experts/1/package.yaml", "  - within: {roles: [experts]", "  - within: {roles: [expert]");
    let out = check(&copy);
    assert_refused(&out, "serving/a-name-for-nothing");
    assert!(out.stdout.contains("names the role 'expert'"), "{}", out.stdout);
}

/// `requires:` is the plainest relation — the role's engine lists the
/// capability — and is refused under the rule records use for an engine that
/// cannot (docs/102 §6.2), at the role's binding.
#[test]
fn a_required_capability_the_engine_lacks_is_refused() {
    // The package's tuned value is steered by the same signal; with that
    // line out, only `requires:` names it, and the refusal is the role's.
    let copy = serving_support::edited_all(
        TREE,
        &[
            ("engines/token-engine.yaml", "  acceptance-rate:", "  accepted:"),
            ("packages/drafts/1/package.yaml", "    steered-by: [acceptance-rate]\n", ""),
        ],
    );
    let copy = serving_support::repinned(&copy);
    let out = check(&copy);
    assert_refused(&out, "serving/an-engine-that-cannot");
    assert!(
        out.stdout.contains("'writers' plays 'writers' of 'drafts@1', which needs its engine to list 'metrics.acceptance-rate'"),
        "{}",
        out.stdout
    );
}
