//! **One deployment renders on two targets** (docs/102 §14 phase 2's fixture;
//! plan §5.4 rule 1, §11).
//!
//! The hole. A deployment says what is served, never where it is rendered;
//! if two targets read it differently — a different image, other launch
//! arguments, another device count — the same revision serves two different
//! things depending on the site. And in one render set, a field read by two
//! targets is a pool started twice, or a route written into two places that
//! then disagree.
//!
//! What is held, through `pact render`, on `chat-a` and the Dynamo and LWS
//! records:
//! - rendered on each alone, it renders with no refusal, every field comes
//!   out exactly once, and both start the same engine process: the same
//!   image and the same launch arguments the engine record gives, the same
//!   devices, and the standard labels (`pact/deployment`, `pact/pool`,
//!   `pact/revision`). With no lock each is the revision of its own target's
//!   record; locked for both, both are labelled with the one locked revision;
//! - rendered as one set (both orders), every field is covered, and no
//!   field is read by both targets: the harness gives each field to the
//!   first target whose record carries it, and the other writes nothing of
//!   it (two readers of a pool start it twice). A piece's carrying or an
//!   `unrendered` entry said by both is reported twice and is not held here
//!   (`requests-to-integration.md` R-S9-1).
//!
//! Mutation, measured: a renderer that reads a field it was not assigned
//! (the LWS renderer's pools taken from every pool, not `Slice.assigned`)
//! fails `rendered_together_each_field_has_one_target` — which is how it
//! fails today in the order Dynamo, then LWS: LWS starts the pool Dynamo was
//! given. It waits on the LWS renderer rendering only the pools assigned to
//! it (`requests-to-integration.md` R-S9-1, with R-S5-4 and R-S6-3).

mod render_support;
mod serving_support;

use render_support::*;

const PAIR: [&str; 2] = ["dynamo", "lws"];

#[test]
fn chat_a_renders_alone_on_each_and_starts_the_same_engine() {
    let root = overlay();
    let c = compile(&root, "chat-a");
    let revision = |name: &str| {
        let r = render(&root, "chat-a", &[target(&root, name).as_str()]);
        assert!(r.ok(), "{}", r.label());
        r.json["revision"].clone()
    };
    for name in PAIR {
        let t = target(&root, name);
        let r = render(&root, "chat-a", &[t.as_str()]);
        let s = r.target(&t);
        assert!(r.ok() && s.refusals.is_empty(), "{}: {:?}", r.label(), s.refusals);
        for f in &c.fields {
            if let Err(e) = covered_once(f, &r) {
                panic!("{}: {e}", r.label());
            }
        }
        let text = s.objects_text();
        for needle in [
            "registry.example/token-engine-a:1.4",
            "\"serve\"",
            "\"chat-model-a\"",
            "\"--max-running-requests\"",
            "\"128\"",
            "\"pact/deployment\"",
            "\"pact/pool\"",
            "\"pact/revision\"",
            "example.com/accelerator",
        ] {
            assert!(text.contains(needle), "{}: {needle} is in no object", r.label());
        }
    }
    assert_ne!(revision(PAIR[0]), revision(PAIR[1]), "with no lock, a revision is of the target it is rendered on");
    let (a, b) = (target(&root, PAIR[0]), target(&root, PAIR[1]));
    let d = root.join("deployments/chat-a").to_string_lossy().into_owned();
    let r = serving_support::run_in(None, &["check", "--lock", &d, "--target", &a, "--target", &b]);
    assert!(r.ok(), "{}", r.stderr);
    assert_eq!(revision(PAIR[0]), revision(PAIR[1]), "locked for both, one revision on both");
}

#[test]
fn rendered_together_each_field_has_one_target() {
    let root = overlay();
    let c = compile(&root, "chat-a");
    let (a, b) = (target(&root, PAIR[0]), target(&root, PAIR[1]));
    let mut wrong = Vec::new();
    for order in [[a.as_str(), b.as_str()], [b.as_str(), a.as_str()]] {
        let r = render(&root, "chat-a", &order);
        for f in &c.fields {
            let cov = covers(f, &r);
            let readers: Vec<&Cover> = cov.iter().filter(|x| matches!(x, Cover::Read(_))).collect();
            if readers.len() > 1 {
                wrong.push(format!("{}: {} is read by both targets: {readers:?}", r.label(), f.path));
            }
            if cov.is_empty() {
                wrong.push(format!("{}: {} is covered by neither target", r.label(), f.path));
            }
        }
    }
    assert!(wrong.is_empty(), "{} field(s) held wrongly by one set:\n{}", wrong.len(), wrong.join("\n"));
}
