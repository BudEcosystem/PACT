//! **Co-writers and observe()** (docs/102 §6.3, plan §5.7; doc 102 test 29,
//! render half): AIBrix's PodAutoscaler is never emitted and is listed as
//! turned off on every render that reads a count; the gateway's
//! `routing-strategy` header has no switch any surviving file shows, so it
//! is listed in the record, never claimed off, and read back as on. Reading
//! the rendered objects back gives every unit at the locked revision, with
//! its role, mode and count; a PodAutoscaler the cluster returns beside them
//! is reported on.
//!
//! Mutations, measured (each made in the renderer, seen to fail the test
//! named, and undone):
//! - a PodAutoscaler object emitted beside the StormService (and
//!   `w.disabled` dropped) → `the_autoscaler_is_never_emitted_and_is_listed_off`
//!   (the harness also refuses: `serving/a-co-writer-left-writing`);
//! - observe() reading the role's name through the `role-replicas` slot →
//!   `observe_gives_every_unit_at_the_locked_revision`;
//! - observe() reporting every co-writer off → `a_pod_autoscaler_the_cluster_returns_is_reported_on`.

mod support;

use pact_render::targets::aibrix::{AUTOSCALER, Aibrix, STRATEGY_HEADER};
use pact_render::{Body, CoWriterState, Object, Renderer, TargetRecord};
use serde_json::json;
use support::*;

/// A unit read back: its id, revision, role, mode and count.
type Unit = (String, Option<String>, Option<String>, Option<String>, Option<i64>);

fn aibrix_record(c: &pact_loader::serving::Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "aibrix").unwrap()
}

#[test]
fn the_autoscaler_is_never_emitted_and_is_listed_off() {
    let c = example();
    let record = aibrix_record(&c);
    let autoscaler_kind = record.objects[AUTOSCALER].kind.clone();
    assert!(record.co_writer(STRATEGY_HEADER).is_some(), "the header switch is listed, with its risk");
    let names: Vec<String> = c.catalogue().deployments().unwrap().keys().cloned().collect();
    for d in names {
        let (rd, lock) = compile(&c, &d);
        let set = render(&rd, &lock, &[request("aibrix", &Aibrix, record.clone(), None)], &every_piece());
        let t = &set.targets[0];
        assert!(!t.objects.iter().any(|o| o.kind == autoscaler_kind), "{d}: no {autoscaler_kind} is ever emitted");
        assert!(
            t.disabled_co_writers.iter().any(|w| w.name == AUTOSCALER && w.how == "omitted"),
            "{d}: {:#?}",
            t.disabled_co_writers
        );
        assert!(!t.disabled_co_writers.iter().any(|w| w.name == STRATEGY_HEADER), "{d}: no switch is written, so none is claimed");
        assert!(!t.refusals.iter().any(|r| r.rule == "serving/a-co-writer-left-writing"), "{d}: {:#?}", t.refusals);
    }
}

#[test]
fn observe_gives_every_unit_at_the_locked_revision() {
    let c = example();
    let record = aibrix_record(&c);
    let (rd, lock) = compile(&c, "chat-b-pd");
    let set = render(&rd, &lock, &[request("aibrix", &Aibrix, record.clone(), None)], &every_piece());
    let seen = Aibrix.observe(&set.targets[0].objects, &record);
    let units: Vec<Unit> = seen.units.iter().map(|u| (u.unit.clone(), u.revision.clone(), u.role.clone(), u.mode.clone(), u.replicas)).collect();
    let mode = record.spelling("scaling", "bounded", "mode").map(str::to_string);
    let role = |k: &str| record.spelling("work-kinds", k, "role-name").map(str::to_string);
    assert_eq!(
        units,
        [
            ("chat-b-pd#pool/readers/unit".to_string(), Some(lock.short()), role("prefill"), mode.clone(), Some(1)),
            ("chat-b-pd#pool/writers/unit".to_string(), Some(lock.short()), role("decode"), mode, Some(1)),
        ]
    );
    assert_eq!(
        seen.co_writers,
        [(AUTOSCALER.to_string(), CoWriterState::Disabled), (STRATEGY_HEADER.to_string(), CoWriterState::Enabled)]
    );
}

#[test]
fn a_pod_autoscaler_the_cluster_returns_is_reported_on() {
    let c = example();
    let record = aibrix_record(&c);
    let (rd, lock) = compile(&c, "chat-a");
    let set = render(&rd, &lock, &[request("aibrix", &Aibrix, record.clone(), None)], &every_piece());
    let mut objects = set.targets[0].objects.clone();
    let kind = record.objects[AUTOSCALER].kind.clone();
    objects.push(Object {
        id: format!("chat-a#aibrix/{kind}/chat-a"),
        target: "aibrix".into(),
        kind: kind.clone(),
        name: "chat-a".into(),
        file: "scaler.yaml".into(),
        body: Body::Manifest(json!({"kind": kind})),
    });
    let seen = Aibrix.observe(&objects, &record);
    assert!(seen.co_writers.contains(&(AUTOSCALER.to_string(), CoWriterState::Enabled)), "{:?}", seen.co_writers);
}
