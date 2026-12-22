//! **A research deployment bound by mistake is refused** (docs/102 §5.1, §5.4
//! (2); plan §5 "a research package bound by mistake", D8).
//!
//! A binding record (`bindings/<name>.yaml`) says which model each agent of a
//! workspace is bound to. When every `served-by` line of that model's row
//! names a deployment that is not bindable — it uses a research package
//! whose gate is shut, or runs on a research engine — no call of that agent
//! could ever reach the model: the binding is refused at check,
//! `serving/a-binding-to-a-research-deployment`, on its `model:` line,
//! naming the deployment and what it waits for. A model served by a released
//! deployment as well is bound through that one, and a model the catalogue
//! has no row for is not this rule's.
//!
//! The hole, measured before: a binding to a model only a research
//! deployment served checked clean; only the row's note said it was never
//! bound.
//!
//! Mutation, measured: `research::check` not calling `bindings` fails
//! `a_binding_to_a_model_only_research_serves_is_refused`; treating any
//! research line as enough (dropping the `only_research = false` on a
//! bindable line) fails `a_model_a_released_deployment_also_serves_is_bound_through_it`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const TREE: &str = "serving-step-loop";
const BOUND: &str = "serving/a-binding-to-a-research-deployment";

fn laid() -> PathBuf {
    let dst = fresh(TREE);
    copy_tree(&example(), &dst);
    copy_tree(&tree(TREE), &dst);
    dst
}

fn edit(root: &Path, file: &str, from: &str, to: &str) {
    let p = root.join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains(from), "{file} drifted: {from:?}");
    std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
}

fn bind(root: &Path, model: &str) {
    std::fs::create_dir_all(root.join("bindings")).unwrap();
    std::fs::write(
        root.join("bindings/step-desk.yaml"),
        format!(
            "workspace: step-desk\ndigest: \"sha256:0000000000000000000000000000000000000000000000000000000000000001\"\nbinds:\n  - {{agent: writer, model: {model}}}\n"
        ),
    )
    .unwrap();
}

const MOE_PD: &str = "      - runtime: token-engine-b\n        deployment: moe-pd\n";

#[test]
fn a_binding_to_a_model_only_research_serves_is_refused() {
    let root = laid();
    edit(&root, "catalog.yaml", MOE_PD, "      - runtime: step-engine\n        deployment: experts-elastic\n");
    bind(&root, "moe-model-a");
    let out = check(&root);
    assert_refused(&out, BOUND);
    assert_eq!(out.count(BOUND), 1, "{}", out.stdout);
    assert!(out.stdout.contains("'experts-elastic'"), "it names the deployment:\n{}", out.stdout);
    assert!(out.stdout.contains("'elastic-ep@1'"), "and the package that makes it research:\n{}", out.stdout);
    assert!(out.stdout.contains("'verbs.resize-unit' on 'writers'"), "and what it waits for:\n{}", out.stdout);
    assert!(out.stdout.contains("bindings/step-desk.yaml"), "at the binding's line:\n{}", out.stdout);
}

#[test]
fn a_model_a_released_deployment_also_serves_is_bound_through_it() {
    let root = laid();
    edit(
        &root,
        "catalog.yaml",
        MOE_PD,
        "      - runtime: token-engine-b\n        deployment: moe-pd\n      - runtime: step-engine\n        deployment: afd-one\n",
    );
    bind(&root, "moe-model-a");
    let out = check(&root);
    assert_eq!(out.count(BOUND), 0, "{}", out.stdout);
    assert!(out.ok, "{}", out.stdout);
}

#[test]
fn a_binding_to_a_research_engine_is_refused_too() {
    let root = laid();
    edit(&root, "engines/token-engine-a.yaml", "kind: released", "kind: research");
    bind(&root, "chat-model-a");
    let out = check(&root);
    assert_refused(&out, BOUND);
    assert!(out.stdout.contains("runs on the research engine 'token-engine-a'"), "{}", out.stdout);
}

#[test]
fn a_tree_with_no_binding_to_research_is_not_refused() {
    let root = laid();
    bind(&root, "moe-model-a");
    let out = check_with(&["--deny-warnings"], &root);
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.count(BOUND), 0);
}
