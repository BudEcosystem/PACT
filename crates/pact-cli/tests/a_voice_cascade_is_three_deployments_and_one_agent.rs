//! **A voice cascade is three deployments and one agent** (docs/101 §4.12h,
//! acceptance test 40).
//!
//! A voice agent hears, thinks and speaks: speech to text, an agent turn, text
//! to speech. Serving does not compose the three. Each speech model is served
//! by a deployment of its own, and the agent's `voice:` block names the two
//! models. So the agent's evals cover the whole cascade, and no deployment
//! knows another exists.
//!
//! What is held:
//! - In the worked catalogue `examples/serving`, the transcription row and the
//!   speech row are served by two different deployments (`listen`, `speak`),
//!   each binding only its own model, and both check clean.
//! - No field anywhere under the `deployment` group of `spec/schema.yaml`
//!   names a deployment (`names: deployments`), so no deployment can be
//!   written to name another. The walk covers every group a deployment
//!   reaches.
//!
//! The hole, measured before: nothing held it. A `cascade-to:` or `then-call:`
//! field on a deployment would have loaded, and the composition the agent owns
//! would have moved into serving, where no eval sees it.
//!
//! Mutation, measured: add a field `next: {type: text, names: deployments}` to
//! the `route` group. [`a_deployment_field_naming_a_deployment_is_caught`]
//! makes that copy of the schema and [`naming_deployments`] finds the field.

mod serving_support;

use std::collections::BTreeSet;

use pact_diag::Diagnostics;
use pact_schema::from_doc::schema_from_yaml;
use pact_schema::{Schema, Ty};
use serde_json::Value;
use serving_support::{assert_clean, check_with, pact, repo};

fn schema_text() -> String {
    std::fs::read_to_string(repo().join("spec/schema.yaml")).expect("spec/schema.yaml")
}

fn schema_of(text: &str) -> Schema {
    let mut diags = Diagnostics::new();
    let schema = schema_from_yaml(text, &mut diags);
    assert!(!diags.has_errors(), "the schema loads clean");
    schema
}

fn groups_in(ty: &Ty, out: &mut Vec<String>) {
    match ty {
        Ty::Group(g) => out.push(g.clone()),
        Ty::ListOf(inner) | Ty::MapOf(inner) => groups_in(inner, out),
        _ => {}
    }
}

/// Every field of every group a deployment reaches that names deployments,
/// as `group.field`.
fn naming_deployments(schema: &Schema) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut todo = vec!["deployment".to_string()];
    let mut found = Vec::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let group = schema
            .group(&name)
            .unwrap_or_else(|| panic!("the schema has no group '{name}'"));
        for field in &group.fields {
            if field.names.iter().any(|n| n.trim_start_matches('^') == "deployments") {
                found.push(format!("{name}.{}", field.name));
            }
            groups_in(&field.ty, &mut todo);
        }
    }
    assert!(seen.len() > 10, "the walk reached only {seen:?}; it is broken");
    found
}

#[test]
fn no_field_a_deployment_can_hold_names_another_deployment() {
    let found = naming_deployments(&schema_of(&schema_text()));
    assert!(
        found.is_empty(),
        "a deployment can name another deployment through {found:?}; a cascade is composed by the \
         agent's `voice:` block, never by serving"
    );
}

#[test]
fn a_deployment_field_naming_a_deployment_is_caught() {
    let text = schema_text();
    let anchor = "  route:\n    describe: ";
    let at = text.find(anchor).expect("the schema has a `route` group");
    let fields = text[at..].find("    fields:\n").expect("route has fields") + at + "    fields:\n".len();
    let mut mutated = text.clone();
    mutated.insert_str(
        fields,
        "      next:\n        type: text\n        names: deployments\n        surface: S-ROUTE\n        tier: expert\n        help: the deployment this one hands its answer to\n",
    );
    let found = naming_deployments(&schema_of(&mutated));
    assert_eq!(found, vec!["route.next".to_string()]);
}

#[test]
fn the_two_speech_models_are_served_by_two_deployments_each_its_own() {
    assert_clean(&check_with(&["--deny-warnings"], repo().join("examples/serving")));
    let out = pact().arg("show").arg(repo().join("examples/serving")).output().expect("pact runs");
    assert!(out.status.success());
    let shown: Value = serde_json::from_slice(&out.stdout).unwrap();

    let served = |kind: &str| -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (model, row) in shown["models"].as_object().into_iter().flatten() {
            if row["kind"] != kind {
                continue;
            }
            for line in row["served-by"].as_array().into_iter().flatten() {
                if let Some(d) = line["deployment"].as_str() {
                    out.push((model.clone(), d.to_string()));
                }
            }
        }
        out
    };
    let listen = served("transcription");
    let speak = served("speech");
    assert_eq!(listen.len(), 1, "one transcription row served: {listen:?}");
    assert_eq!(speak.len(), 1, "one speech row served: {speak:?}");
    let (listen_model, listen_d) = &listen[0];
    let (speak_model, speak_d) = &speak[0];
    assert_ne!(listen_d, speak_d, "the two speech models are two deployments");

    for (deployment, model, other) in [(listen_d, listen_model, speak_d), (speak_d, speak_model, listen_d)] {
        let d = &shown["deployments"][deployment.as_str()];
        assert!(d.is_object(), "{deployment} exists");
        let mut models = BTreeSet::new();
        for (_, pool) in d["pools"].as_object().into_iter().flatten() {
            for m in pool["models"].as_array().into_iter().flatten() {
                models.insert(m.as_str().unwrap().to_string());
            }
        }
        assert_eq!(models, BTreeSet::from([model.clone()]), "{deployment} serves only its own model");
        assert!(
            !d.to_string().contains(&format!("\"{other}\"")),
            "{deployment} names {other} somewhere"
        );
    }
}
