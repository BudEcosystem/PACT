//! A verb is realised as one call of the closed set of call shapes, read
//! from the record of the pool's engine under the pool's capability key
//! (docs/102 §6.4); a verb the record gives no call is `unsupported`, and the
//! planner makes the change a unit replacement instead.
//!
//! The fixture is `tests/trees/serving-agent`: one pool, `together`, on
//! `agent-engine`, whose record gives each verb a call of a different shape.
//!
//! Mutation, measured: `shape_of` reading `http-then-poll` as `Http` fails
//! `each_shape_is_read_with_its_fields`; not sorting a body by pointer fails
//! it too (the record writes `/request` before `/axis`); reading a verb with no `call:` as `Restart` fails
//! `a_verb_with_no_call_is_unsupported`; dropping the `unsaid` check in
//! `verb_call` fails `a_verb_that_leaves_out_what_holds_around_it_is_refused`;
//! reading `reversible: unknown` as true fails
//! `what_holds_around_the_call_is_read_from_the_token`.

mod support;

use camino::Utf8PathBuf;
use pact_control::agent::call::{self, CANNOT, UNSAID};
use pact_control::agent::{CallShape, VerbCall};
use pact_control::walker::{FieldSet, ValueSource};
use pact_loader::serving::Checked;
use pact_loader::serving::resolved::ResolvedDeployment;

fn agent() -> (Checked, ResolvedDeployment) {
    let root = Utf8PathBuf::from_path_buf(support::repo().join("tests/trees/serving-agent")).unwrap();
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, _) = support::compile(&c, "assist");
    (c, rd)
}

fn realise(c: &Checked, rd: &ResolvedDeployment, verb: &str) -> VerbCall {
    call::realise(rd, "together", verb, &c.catalogue()).unwrap_or_else(|r| panic!("{verb}: {}", r.message()))
}

#[test]
fn each_shape_is_read_with_its_fields() {
    let (c, rd) = agent();
    assert_eq!(
        realise(&c, &rd, "drain").shape,
        CallShape::Http { method: "POST".into(), path: "/drain".into(), body: vec![] }
    );
    assert_eq!(
        realise(&c, &rd, "resize").shape,
        CallShape::HttpThenPoll {
            method: "POST".into(),
            path: "/resize".into(),
            body: vec![
                FieldSet { pointer: "/axis".into(), source: ValueSource::Literal(serde_json::json!("tp")) },
                FieldSet { pointer: "/request".into(), source: ValueSource::Minted("uuid".into()) },
            ],
            status_pointer: "/state".into(),
            until_value: "done".into(),
        }
    );
    assert_eq!(
        realise(&c, &rd, "weights.update").shape,
        CallShape::FileReplaceThenReload { file: "/weights/current".into(), reload_path: "/reload".into() }
    );
    assert_eq!(realise(&c, &rd, "memory.release").shape, CallShape::Signal("USR1".into()));
    assert_eq!(realise(&c, &rd, "replace").shape, CallShape::Restart);
    assert_eq!(
        realise(&c, &rd, "adapters.unload").shape,
        CallShape::Http { method: "DELETE".into(), path: "/adapters".into(), body: vec![] }
    );
}

#[test]
fn a_verb_with_no_call_is_unsupported() {
    let (c, rd) = agent();
    let scale = realise(&c, &rd, "scale");
    assert_eq!(scale.shape, CallShape::Unsupported);
    assert_eq!(scale.shape.word(), "unsupported");
    assert_eq!(scale.if_pre_empted, "abort-safe", "an unsupported verb still says what holds around it");
}

#[test]
fn what_holds_around_the_call_is_read_from_the_token() {
    let (c, rd) = agent();
    let resume = realise(&c, &rd, "resume");
    assert_eq!(resume.needs_first, ["drained"]);
    assert_eq!((resume.if_pre_empted.as_str(), resume.on_lease_expiry.as_str()), ("abort-safe", "resume"));
    assert!(resume.reversible);
    let weights = realise(&c, &rd, "weights.update");
    assert!(!weights.reversible, "`reversible: unknown` reads as no");
    assert_eq!(weights.if_pre_empted, "poison-unit");
    assert!(realise(&c, &rd, "drain").needs_first.is_empty());
}

#[test]
fn a_verb_the_engine_does_not_list_is_refused() {
    let (c, rd) = agent();
    let r = call::realise(&rd, "together", "kv.export", &c.catalogue()).unwrap_err();
    assert_eq!(r.rule, CANNOT);
    assert!(r.message().contains("kv.export"), "{}", r.message());
    assert_eq!(r.path.as_deref(), Some("pools.together.engine"));
    let none = call::realise(&rd, "no-such-pool", "drain", &c.catalogue()).unwrap_err();
    assert_eq!(none.rule, CANNOT);
}

#[test]
fn a_verb_that_leaves_out_what_holds_around_it_is_refused() {
    let token = pact_doc::parse_yaml(
        "source: s\ncall: {shape: http-then-poll, method: POST, path: /x}\nneeds-first: []\nif-pre-empted: abort-safe\n",
        camino::Utf8Path::new("t.yaml"),
    )
    .unwrap();
    let r = call::verb_call("resize", &token).unwrap_err();
    assert_eq!(r.rule, UNSAID);
    for missing in ["on-lease-expiry", "call.status-pointer", "call.until-value"] {
        assert!(r.message().contains(missing), "{missing}: {}", r.message());
    }
}
