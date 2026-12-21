//! docs/102 §6.2 `confirm(pool, describe-output)` and §10 "a new engine
//! build breaks a plugin's ABI": a record is never trusted alone. What an
//! engine reports at start (its describe output, `describe-version: 1`,
//! decoded strictly) is held to every token the pool was resolved under, its
//! build and platform, and every verb a change names on it; each miss is
//! refused by name under `serving/a-record-the-engine-does-not-bear-out`.
//!
//! The fixture is `tests/trees/serving-agent`, and the two describe outputs
//! beside it in `.describe/` (a dot-folder, which the catalogue loader never
//! reads): `together.json`, as the record says, and `together-drifted.json`,
//! from a build 2.1 that dropped the setting `adapters.slots` and the verb
//! `adapters.load` the deployment's change names.
//!
//! Mutation, measured: `confirm_verbs` not holding the build fails
//! `a_drifted_build_is_refused_by_name` (two refusals, not three); not
//! holding the tokens fails it too; `confirm_in` holding no verbs (the
//! changes' verbs left out) fails it too; reading the describe output
//! without `deny_unknown_fields` fails `a_describe_output_reads_strictly`.

use camino::Utf8PathBuf;
use pact_control::agent::start::{DOES_NOT_BEAR_OUT, confirm_in};
use pact_control::agent::{DESCRIBE_DOES_NOT_READ, Describe, read_describe};
use pact_loader::serving::resolved::{ResolvedDeployment, resolve};
use pact_loader::serving::{checked, resolve as merge};

fn repo() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn assist() -> ResolvedDeployment {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let root = Utf8PathBuf::from_path_buf(repo().join("tests/trees/serving-agent")).unwrap();
    let c = checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let cat = c.catalogue();
    let m = merge::merged(&cat).into_iter().find(|m| m.name == "assist").unwrap();
    resolve(&cat, &m, None).unwrap_or_else(|d| panic!("{d:?}"))
}

fn describe(file: &str) -> Describe {
    let path = repo().join("tests/trees/serving-agent/.describe").join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    read_describe(&text, file).unwrap_or_else(|d| panic!("{d:?}"))
}

#[test]
fn the_describe_output_the_record_promises_confirms() {
    assert_eq!(confirm_in(&assist(), "together", &describe("together.json")), Ok(()));
}

#[test]
fn a_drifted_build_is_refused_by_name() {
    let refused = confirm_in(&assist(), "together", &describe("together-drifted.json")).unwrap_err();
    assert!(refused.iter().all(|r| r.rule == DOES_NOT_BEAR_OUT && r.path.as_deref() == Some("pools.together.engine")));
    let says: Vec<String> = refused.iter().map(|r| r.message()).collect();
    assert_eq!(says.len(), 3, "{says:#?}");
    assert!(says[0].contains("build 2.0") && says[0].contains("build 2.1"), "{}", says[0]);
    assert!(says[1].contains("settings 'adapters.slots'"), "{}", says[1]);
    assert!(says[2].contains("'adapters.load'"), "{}", says[2]);
    assert!(refused.iter().all(|r| !r.fact.contains("'drain'")), "drain is still listed, so it is not refused");
}

#[test]
fn a_describe_output_reads_strictly() {
    let bad = read_describe(r#"{"describe-version": 1, "engine": "agent-engine", "build": "2.0", "abi": "x"}"#, "d.json").unwrap_err();
    assert_eq!(bad[0].rule, DESCRIBE_DOES_NOT_READ);
    assert!(bad[0].message.contains("abi"), "{}", bad[0].message);
}
