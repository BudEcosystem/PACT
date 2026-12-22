//! `served-first` is derived from an agent's `feel:`, one class at a time
//! (docs/102 §6.8; phase 6, D11): the caller class of an agent is the
//! `callers:` key equal to its feel word; a class named after a feel in
//! `spec/serving-fit.yaml` `served-first-feels:` that says nothing is
//! served first, and one that is not stays as written — never a
//! deployment-wide value. Written `no` against such a feel, the deployment
//! promises less than an agent of that feel needs
//! (`serving/a-promise-below-what-a-bound-agent-needs`, in the agent's
//! terms); `served-first: yes` on a class when every class is served first
//! is warned (`serving/served-first-for-everyone`). On
//! `tests/trees/serving-callers` over `examples/serving`.
//!
//! What the catalogue check can see: a binding records each agent and its
//! model, never its feel, so the check reads the class's name as the feel
//! it serves; `callers::agent_needs` holds one agent whose feel is known.
//!
//! Mutation, measured: deriving `yes` for every class that says nothing
//! (deployment-wide) fails `a_class_not_named_after_such_a_feel_is_not_derived`;
//! deriving nothing (ignoring `served-first-feels:`) fails
//! `a_class_named_after_an_interactive_feel_is_served_first`; not refusing
//! a written `no` fails `written_no_against_such_a_feel_is_refused_in_agent_terms`.

mod serving_support;

use pact_loader::serving::callers::{ServedFirst, agent_needs, classes, served_first};
use serving_support::*;

const DEPLOYMENT: &str = "deployments/chat-b-pd/deployment.yaml";

/// The callers tree over a copy of the worked catalogue, then each edit.
fn callers_tree(changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh("callers");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-callers"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

fn deployment(root: &str) -> pact_doc::Node {
    let file = format!("{root}/{DEPLOYMENT}");
    pact_doc::parse_yaml(&std::fs::read_to_string(&file).unwrap(), camino::Utf8Path::new(&file)).unwrap()
}

fn said(o: &Outcome, severity: &str) -> usize {
    o.told.iter().filter(|(s, _)| s == severity).count()
}

#[test]
fn a_class_named_after_an_interactive_feel_is_served_first() {
    let root = callers_tree(&[]);
    let c = check_with(&["--deny-warnings"], &root);
    assert!(c.ok && said(&c, "error") + said(&c, "warning") == 0, "{}", c.stdout);
    let d = deployment(&root);
    assert_eq!(served_first(&d, "interactive"), ServedFirst::FromFeel("interactive".into()));
    assert!(served_first(&d, "interactive").yes());
}

#[test]
fn a_class_not_named_after_such_a_feel_is_not_derived() {
    let root = callers_tree(&[]);
    let d = deployment(&root);
    assert_eq!(served_first(&d, "batch"), ServedFirst::Unsaid, "never deployment-wide");
    let all: Vec<(String, bool)> = classes(&d).into_iter().map(|(c, f)| (c, f.yes())).collect();
    assert_eq!(all, [("batch".to_string(), false), ("interactive".to_string(), true)]);
    // A third class, written `yes`, beside one that says nothing: not
    // everyone is served first, so nothing is warned.
    let root = callers_tree(&[(DEPLOYMENT, "  batch:\n", "  conversational:\n    served-first: yes\n  batch:\n")]);
    let c = check_with(&["--deny-warnings"], &root);
    assert_eq!(c.count("serving/served-first-for-everyone"), 0, "{}", c.stdout);
    assert!(c.ok, "{}", c.stdout);
}

#[test]
fn written_no_against_such_a_feel_is_refused_in_agent_terms() {
    let root = callers_tree(&[(DEPLOYMENT, "  interactive:\n", "  interactive:\n    served-first: no\n")]);
    let c = check(&root);
    assert_refused(&c, "serving/a-promise-below-what-a-bound-agent-needs");
    assert_eq!(c.count("serving/a-promise-below-what-a-bound-agent-needs"), 1, "{}", c.stdout);
    assert!(c.stdout.contains("An agent that feels 'interactive'"), "{}", c.stdout);
    assert!(c.stdout.contains("a first reply within 1s"), "{}", c.stdout);
    // `batch` is no served-first feel: `no` there is the class's own word.
    let root = callers_tree(&[(DEPLOYMENT, "  batch:\n", "  batch:\n    served-first: no\n")]);
    assert_eq!(check(&root).count("serving/a-promise-below-what-a-bound-agent-needs"), 0);
    // An agent whose feel is known is held to its own class.
    let d = deployment(&callers_tree(&[(DEPLOYMENT, "  interactive:\n", "  interactive:\n    served-first: no\n")]));
    let one = agent_needs("chat-b-pd", &d, "refund-desk", "interactive").expect("refused");
    assert!(one.message.contains("The agent 'refund-desk' feels 'interactive'"), "{}", one.message);
    assert!(agent_needs("chat-b-pd", &d, "night-batch", "batch").is_none());
}

#[test]
fn served_first_on_every_class_is_warned() {
    let root = callers_tree(&[(DEPLOYMENT, "    shares-fairly-by: project\n", "    shares-fairly-by: project\n    served-first: yes\n")]);
    let c = check(&root);
    assert_eq!(c.count("serving/served-first-for-everyone"), 1, "{}", c.stdout);
    assert_eq!(c.severity_of("serving/served-first-for-everyone"), Some("warning"));
    assert!(c.stdout.contains("'interactive' (from its feel 'interactive')"), "{}", c.stdout);
}
