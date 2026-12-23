//! L0 references (docs/102 §7.1 row L0; plan §4.2): built from a real
//! workspace and its trace through `pact_ir::build::build`, every L0 node is
//! a `{workspace, path, digest}` reference that resolves back into the
//! loaded workspace (or into the shipped loop it names), at the digest
//! `pact demand` names, and no text of the workspace reaches the IR.
//!
//! The fixture is `tests/trees/serving-ir-agent` (a host's catalogue with
//! the workspace `desk/` beside it) and, for a workspace full of prose,
//! `examples/refund-desk` against `examples/serving`'s `chat-b-pd`.
//!
//! Owner: slice S2 of phases 5-6.

mod support;

use pact_ir::build::{Inputs, build};
use pact_ir::ir::{Ir, Level};

const TREE: &str = "tests/trees/serving-ir-agent";

/// The IR of `deployment` of the catalogue at `catalogue` with the workspace
/// at `workspace` and, when given, its trace (all repository-relative).
fn ir_with(catalogue: &str, deployment: &str, workspace: &str, trace: Option<&str>) -> (Ir, pact_doc::Node, String) {
    let c = support::checked(&support::utf8(support::repo().join(catalogue)));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, lock) = support::compile(&c, deployment);
    let ws = support::workspace(workspace);
    let name = pact_loader::serving::text_of(ws.get("name").unwrap()).unwrap();
    let demands = match trace {
        Some(t) => support::demands(&ws, t, None),
        None => pact_control::demand::derive(&ws, None, None).unwrap(),
    };
    let input = support::workspace_input(&name, &ws, demands);
    let digest = input.digest.clone();
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    inputs.workspace = Some(input);
    let ir = build(&inputs);
    (ir, ws.clone(), digest)
}

/// Every string of `n` a person wrote as prose: a text of three words or
/// more (a value such as `0.05 USD` is a figure, not prose).
fn prose(n: &pact_doc::Node, out: &mut Vec<String>) {
    match &n.value {
        pact_doc::Value::Str(s) if s.split_whitespace().count() > 2 => out.push(s.trim().to_string()),
        pact_doc::Value::List(l) => l.iter().for_each(|i| prose(i, out)),
        pact_doc::Value::Map(m) => m.values().for_each(|e| prose(&e.node, out)),
        _ => {}
    }
}

fn resolve<'a>(n: &'a pact_doc::Node, path: &str) -> Option<&'a pact_doc::Node> {
    if path.is_empty() {
        return Some(n);
    }
    path.split('.').try_fold(n, |n, k| n.get(k))
}

fn assert_referenced_and_not_copied(ir: &Ir, ws: &pact_doc::Node, name: &str, digest: &str) {
    let l0 = ir.at_level(Level::L0);
    assert!(!l0.is_empty());
    for n in &l0 {
        let r = n.provenance.reference.as_ref().unwrap_or_else(|| panic!("{} holds no reference", n.id));
        assert_eq!(r.workspace, name);
        assert_eq!(r.digest, digest, "{}: the digest `pact demand` names", n.id);
        assert!(resolve(ws, &r.path).is_some(), "{}: '{}' resolves back into the workspace", n.id, r.path);
        assert!(n.id.ends_with(&r.path.replace('/', "%2F")), "{} is keyed by its path {}", n.id, r.path);
    }
    let mut texts = Vec::new();
    prose(ws, &mut texts);
    assert!(texts.len() > 5, "the workspace has prose to leak");
    let printed = support::print(ir);
    for t in texts {
        assert!(!printed.contains(&t), "the IR copies the workspace's text: {t:?}");
    }
}

/// Mutation measured: an L0 reference written as a slashed file path
/// instead of the dotted path fails "resolves"; an agent's `instructions:`
/// copied into its node fails "copies"; a reference at another digest than
/// the loaded document's fails the digest; a binding's `digest:` one digit
/// off `desk/`'s fails the last assertion.
#[test]
fn the_desk_is_referenced_by_path_and_digest_and_never_copied() {
    let (ir, ws, digest) = ir_with(TREE, "tries-a", &format!("{TREE}/desk"), Some(&format!("{TREE}/desk-run.json")));
    assert_referenced_and_not_copied(&ir, &ws, "desk", &digest);
    let mut paths: Vec<&str> = ir.at_level(Level::L0).iter().map(|n| n.provenance.reference.as_ref().unwrap().path.as_str()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "",
            "agents.helper",
            "agents.solver",
            "loops.three-tries.steps.attempt",
            "loops.three-tries.steps.settle",
            "tools.records",
            "workflows.both.steps.both",
            "workflows.both.steps.both.steps.look",
            "workflows.both.steps.both.steps.solve",
            "workflows.both.steps.reply",
        ]
    );
    // The binding records the desk as it is now.
    let c = support::checked(&support::utf8(support::repo().join(TREE)));
    let binding = c.catalogue().binding("desk").unwrap().get("digest").and_then(pact_loader::serving::text_of);
    assert_eq!(binding.as_deref(), Some(digest.as_str()), "bindings/desk.yaml's digest is desk/'s");
}

/// The refund desk's every agent, loop stage and tool is full of prose.
/// Mutation measured: a reference written as a slashed file path, or at
/// another digest than the loaded document's, fails this.
#[test]
fn a_workspace_full_of_prose_reaches_the_ir_as_references_only() {
    let (ir, ws, digest) = ir_with(
        "examples/serving",
        "chat-b-pd",
        "examples/refund-desk",
        Some("tests/trees/serving-demand/refund-desk-run.json"),
    );
    assert_referenced_and_not_copied(&ir, &ws, "refund-desk", &digest);
    assert!(ir.node("refund-desk@ws#loops.careful.steps.re-read").is_some());
    assert!(ir.node("refund-desk@ws#tools.payments").is_some());
}

/// Holds two builds of one input byte-identical. No mutation of this
/// step was found that it alone catches: the frame sorts every list
/// (`Ir::sort`) and the step reads maps through sorted keys.
#[test]
fn the_same_workspace_builds_the_same_ir() {
    let a = ir_with(TREE, "tries-a", &format!("{TREE}/desk"), Some(&format!("{TREE}/desk-run.json"))).0;
    let b = ir_with(TREE, "tries-a", &format!("{TREE}/desk"), Some(&format!("{TREE}/desk-run.json"))).0;
    assert_eq!(support::print(&a), support::print(&b));
    assert_eq!(a.digest(), b.digest());
}
