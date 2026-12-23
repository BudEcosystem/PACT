//! `pact_ir::rewrite::apply`: a patch laid over the one document it is
//! written into, by RFC 7386, in memory; a target the catalogue does not hold
//! is refused (plan §4.3, §5 "a patch onto a target that does not exist").

mod support;

use pact_diag::Diagnostics;
use pact_ir::rewrite::{A_PATCH_WHOSE_TARGET_IS_NOT_THERE, Into as Target, Patch, apply};
use pact_loader::serving::check_loaded;
use serde_json::json;

/// decode-to-wide-ep's patch, instantiated for moe-narrow, makes of it
/// exactly what moe-wide says, and the catalogue it leaves checks clean.
///
/// Mutation, measured: turning a patch's `null` into an empty text (so the
/// key stays, rather than being removed) leaves `tp` in the pool and fails
/// the equality.
#[test]
fn a_deployment_patch_makes_the_deployment_its_fixture_says() {
    let root = support::overlay("serving-rewrites", &[]);
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let body = json!({
        "uses": [{"package": "wide-ep", "version": 1,
                  "digest": "sha256:fb81139754ef18216c4acdb77c4c997eb0d12e0e68121a8c9cc150c3ab07b9a8",
                  "roles": {"experts": "writers", "generating": "write-answer"}}],
        "work": {"write-answer": {"kind": null, "hands-on-every": null}},
        "pools": {"writers": {"can-run": null, "runs": null, "unit": {"parallel": {"tp": null, "dp": 8, "ep": 8}}}}
    });
    let patched = apply(&c.authored, &Patch::new(Target::Deployment, "moe-narrow", body)).expect("moe-narrow is there");
    let get = |n: &pact_doc::Node, d: &str| n.get("deployments").and_then(|x| x.get(d)).map(pact_doc::Node::to_json);
    assert_eq!(get(&patched, "moe-narrow"), get(&c.authored, "moe-wide"));
    // Nothing else moved.
    assert_eq!(get(&patched, "chat-b-pd"), get(&c.authored, "chat-b-pd"));
    let again = check_loaded(&c.root, patched, Diagnostics::new(), &support::schema(), &support::builtin_models());
    assert!(!again.diags.has_errors(), "{}", again.diags.render());
}

/// A record patch merges into `records.<subject>.<name>`; a binding patch
/// into `bindings.<name>`; a workspace patch into the document given.
///
/// Mutation, measured: reading a record target as `<name>/<subject>` fails
/// the first assertion; merging a binding patch at the catalogue's root fails
/// the second; replacing `binds:` whole (RFC 7386 on a list), as the review
/// found it did, drops the other agents' lines and fails the third.
#[test]
fn each_target_is_its_own_document() {
    let root = support::overlay("serving-gate", &[]);
    let c = support::checked(&root);
    let record = apply(&c.authored, &Patch::new(Target::Record, "scorers/load", json!({"build": {"version": "1.1"}}))).unwrap();
    let at = |n: &pact_doc::Node, path: &[&str]| path.iter().try_fold(n, |n, k| n.get(k)).map(pact_doc::Node::to_json);
    assert_eq!(at(&record, &["records", "scorers", "load", "build", "version"]), Some(json!("1.1")));
    let lines = json!([{"agent": "refund-desk", "model": "chat-model-b",
                         "served-as": {"loop": "loops.tries.steps.attempt", "workspace-digest": "sha256:0", "deployment": "chat-b-pd"}}]);
    let binding = apply(&c.authored, &Patch::new(Target::Binding, "refund-desk", json!({"binds": lines}))).unwrap();
    // `binds:` is keyed by agent: the patch's line merges into that agent's,
    // and every other agent's line stays as the binding wrote it.
    let before = at(&c.authored, &["bindings", "refund-desk", "binds"]).unwrap();
    let after = at(&binding, &["bindings", "refund-desk", "binds"]).unwrap();
    let line = |v: &serde_json::Value, agent: &str| v.as_array().unwrap().iter().find(|l| l["agent"] == agent).cloned();
    assert_eq!(after.as_array().unwrap().len(), before.as_array().unwrap().len(), "no agent's line is dropped");
    assert_eq!(line(&after, "refund-desk"), Some(lines[0].clone()));
    for other in before.as_array().unwrap().iter().filter(|l| l["agent"] != "refund-desk") {
        assert_eq!(line(&after, other["agent"].as_str().unwrap()).as_ref(), Some(other), "another agent's line stays");
    }
    assert_eq!(at(&binding, &["bindings", "refund-desk", "workspace"]), Some(json!("refund-desk")));
    let ws = pact_doc::parse_yaml("agents:\n  desk: {model: chat-model-b}\n", camino::Utf8Path::new("workspace.yaml")).unwrap();
    let w = apply(&ws, &Patch::new(Target::Workspace, "desk", json!({"agents": {"desk": {"model": null}}}))).unwrap();
    assert_eq!(w.to_json(), json!({"agents": {"desk": {}}}));
}

/// A deployment, a package fixture, a record or a binding the catalogue does
/// not hold is refused, never created.
///
/// Mutation, measured: answering a missing target with the catalogue as it
/// was (rather than a refusal) fails the first assertion; reading a binding
/// target as the catalogue's root fails it too. The package fixture case
/// holds the `<package>@<version>/<fixture>` path.
#[test]
fn a_patch_onto_a_target_that_does_not_exist_is_refused() {
    let c = support::example();
    let body = json!({"description": "x"});
    for (into, target) in [
        (Target::Deployment, "no-such-deployment"),
        (Target::Deployment, "wide-ep@1/no-such-fixture"),
        (Target::Record, "scorers/no-such-scorer"),
        (Target::Record, "no-slash"),
        (Target::Binding, "no-such-binding"),
    ] {
        let r = apply(&c.authored, &Patch::new(into, target, body.clone())).expect_err(target);
        assert_eq!(r.rule, A_PATCH_WHOSE_TARGET_IS_NOT_THERE, "{target}");
        assert_eq!(r.path.as_deref(), Some(target));
    }
    let fixture = apply(&c.authored, &Patch::new(Target::Deployment, "wide-ep@1/eight-wide", body)).expect("the fixture is there");
    let d = ["packages", "wide-ep", "1", "fixtures", "eight-wide", "description"].iter().try_fold(&fixture, |n, k| n.get(k)).unwrap();
    assert_eq!(d.to_json(), json!("x"));
}
