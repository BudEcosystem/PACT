//! **A machine written in the PACT language is refused like one written in
//! YAML** (docs/101 §2, §9, acceptance 1).
//!
//! A `.pact` file is a second way of writing a workspace, and nothing else: it
//! is read into the same document, and every check is the document's. So a
//! deployment written in one — a `deployment <name>` block, or `deployments:`
//! or `served-by` `deployment:` inside a `models` block — lands exactly where
//! the YAML form would put it, under `models:`, and the specification's own
//! `host-only: yes` refuses it with `schema/a-machine-in-the-tree`. No Rust in
//! the language crate decides it.
//!
//! The hole, measured before: `deployment chat-pd` was not a header the
//! language knew, so it drew `lang/no-such-block` — a refusal that said the
//! word was misspelt and suggested another block, never that a workspace may
//! not name a machine.
//!
//! Mutation, measured: delete the `hosted_in` branch from `Reader::header` in
//! `crates/pact-lang/src/read.rs` and the three `deployment`-block tests fail
//! (`lang/no-such-block`, no `schema/a-machine-in-the-tree`). Deleting
//! `host-only: yes` from `catalog.deployments` turns the refusal into
//! `schema/no-such-name` from inside the block; that attribute is the
//! schema's, measured in `a_deployment_in_an_agent_tree_is_refused.rs`.

mod serving_support;

use serving_support::{Outcome, assert_clean, check_with, fresh};

const MACHINE: &str = "schema/a-machine-in-the-tree";

const DESK: &str = "workspace \"A desk\"\n\nagent greeter\n  description: Says hello.\n  \
                    instructions: Greet whoever writes to you, in one friendly sentence.\n";

/// The desk, written as one `.pact` file with `more` after it, and checked.
fn desk(more: &str) -> Outcome {
    let dir = fresh("pact-language");
    let file = dir.join("desk.pact");
    std::fs::write(&file, format!("{DESK}{more}")).unwrap();
    check_with(&[], &file)
}

/// Refused once, by the specification, and nothing else said.
fn refused_once(said: &Outcome) {
    assert!(!said.ok, "the check passed:\n{}", said.stdout);
    assert_eq!(said.count(MACHINE), 1, "{}", said.stdout);
    assert_eq!(said.told.len(), 1, "one mistake, one message:\n{}", said.stdout);
}

#[test]
fn the_desk_alone_checks_clean() {
    assert_clean(&desk(""));
}

#[test]
fn a_deployment_block_is_refused_at_its_header() {
    let said = desk("\ndeployment chat-pd\n  cluster: site-a\n");
    refused_once(&said);
    assert!(said.stdout.contains("desk.pact:7:1"), "at the header word:\n{}", said.stdout);
    assert_eq!(said.count("lang/no-such-block"), 0, "{}", said.stdout);
}

#[test]
fn a_deployment_block_beside_a_models_block_is_refused_once() {
    let said = desk(
        "\nmodels\n  default: house-model\n  models:\n    house-model:\n      description: a model \
         this machine serves\n      served-by:\n        - runtime: local-runtime\n          \
         endpoint: local\n\ndeployment chat-pd\n  cluster: site-a\n",
    );
    refused_once(&said);
}

#[test]
fn deployments_inside_a_models_block_are_refused() {
    refused_once(&desk("\nmodels\n  deployments:\n    chat-pd: {cluster: site-a}\n"));
}

#[test]
fn a_served_by_deployment_inside_a_models_block_is_refused() {
    refused_once(&desk(
        "\nmodels\n  models:\n    house-model:\n      description: a model\n      served-by:\n        \
         - runtime: local-runtime\n          deployment: chat-pd\n",
    ));
}

#[test]
fn a_deployment_block_with_no_name_says_so() {
    let said = desk("\ndeployment\n  cluster: site-a\n");
    assert!(!said.ok, "{}", said.stdout);
    assert_eq!(said.count("lang/a-block-with-no-name"), 1, "{}", said.stdout);
}
