//! **Co-writers are disabled and listed** (docs/102 §6.3 "Co-writers", §15
//! test 29 `one_writer_per_count_at_run_time`, its render half; plan §5.4
//! rule 5, §5.7).
//!
//! The hole. A target's own planner or autoscaler writes the replica count
//! PACT's controller writes; left running beside it, two writers fight over
//! one count and the deployment's bounds hold only until the target's
//! controller next acts. A renderer must turn every such co-writer off (by
//! never emitting it, or by writing its switch) and say so, and reading the
//! rendered objects back must find it off.
//!
//! What is held, through `pact render`, for every deployment of the worked
//! catalogue (with the edge-case overlay) and every render-target record
//! that lists `co-writers:`:
//! - each co-writer whose `touches` meets a field the target read is listed
//!   in `disabled-co-writers`; one not listed touches nothing the target
//!   read and, when the deployment has a field it touches, is named in the
//!   target's `loses` (a co-writer left on is a declared loss, never a silent
//!   one);
//! - a co-writer of a replica count (`touches: replicas.…`) is disabled on
//!   every render that is not refused (test 29's render half);
//! - the target's renderer, reading the rendered objects back (`observe()`,
//!   in process: the binary has no observe command), reports every
//!   co-writer the render listed as disabled `disabled`.
//!
//! A render the harness refused as `serving/a-co-writer-left-writing` is a
//! failure here too, not a render to skip.
//!
//! Mutation, measured (on a copy of the tree): a renderer that no longer
//! turns its target's
//! autoscaler off (`targets/kserve.rs`, `w.disabled(AUTOSCALER)` removed)
//! fails `every_co_writer_a_render_meets_is_off_and_reads_back_off` (the
//! harness's co-writer refusal on every render that writes a count).

mod render_support;
mod serving_support;

use camino::Utf8Path;
use pact_render::{Body, CoWriterState, Object, TargetRecord};
use render_support::*;

/// A record of the catalogue, read as the harness reads it.
fn record(root: &std::path::Path, name: &str) -> TargetRecord {
    let text = record_text(root, name);
    let node = pact_doc::parse_yaml(&text, Utf8Path::new(&format!("records/render-targets/{name}.yaml")))
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    TargetRecord::read("render-targets", name, &node)
}

/// The rendered objects of one target, as `observe()` takes them.
fn objects(target: &str, said: &Said) -> Vec<Object> {
    said.objects
        .iter()
        .map(|o| {
            let s = |k: &str| o[k].as_str().unwrap_or_default().to_string();
            let body = if let Some(m) = o["body"].get("manifest") {
                Body::Manifest(m.clone())
            } else {
                let t = &o["body"]["text"];
                Body::Text {
                    media_type: t["media-type"].as_str().unwrap_or_default().to_string(),
                    text: t["text"].as_str().unwrap_or_default().to_string(),
                }
            };
            Object { id: s("id"), target: target.to_string(), kind: s("kind"), name: s("name"), file: s("file"), body }
        })
        .collect()
}

#[test]
fn every_co_writer_a_render_meets_is_off_and_reads_back_off() {
    let root = overlay();
    let with: Vec<(String, TargetRecord)> = targets(&root)
        .into_iter()
        .map(|t| {
            let r = record(&root, &t);
            (t, r)
        })
        .filter(|(_, r)| !r.co_writers.is_empty())
        .collect();
    assert!(!with.is_empty(), "no render-target record lists a co-writer: nothing is held");
    let mut wrong = Vec::new();
    let mut disabled_seen = 0;
    for d in deployments(&root) {
        let fields: Vec<String> = compile(&root, &d).fields.into_iter().map(|f| f.path).collect();
        for (t, rec) in &with {
            let r = render(&root, &d, &[t.as_str()]);
            let s = r.target(t);
            for f in s.refusals.iter().filter(|f| f.rule == "serving/a-co-writer-left-writing") {
                wrong.push(format!("{}: {}", r.label(), f.fact));
            }
            if !s.refusals.is_empty() {
                continue;
            }
            for cw in &rec.co_writers {
                let met = s.reads.iter().any(|p| cw.touches.iter().any(|pat| matches(pat, p)));
                let listed = s.disabled.contains(&cw.name);
                let counts = cw.touches.iter().any(|p| p.starts_with("replicas"));
                if (met || counts) && !listed {
                    wrong.push(format!("{}: co-writer {} touches what the target writes and is not listed disabled", r.label(), cw.name));
                }
                let present = fields.iter().any(|p| cw.touches.iter().any(|pat| matches(pat, p)));
                if !listed && present && !s.loses.iter().any(|l| l.contains(&cw.name)) {
                    wrong.push(format!("{}: co-writer {} is left on and no loss names it", r.label(), cw.name));
                }
            }
            let renderer = pact_render::renderer(&s.renderer).unwrap_or_else(|| panic!("no built-in renderer {}", s.renderer));
            let seen = renderer.observe(&objects(t, s), rec);
            for name in &s.disabled {
                disabled_seen += 1;
                match seen.co_writers.iter().find(|(n, _)| n == name) {
                    Some((_, CoWriterState::Disabled)) => {}
                    other => wrong.push(format!("{}: {name} is listed disabled and observe() reads back {other:?}", r.label())),
                }
            }
        }
    }
    assert!(disabled_seen > 0, "no render listed a co-writer disabled");
    assert!(wrong.is_empty(), "co-writers left writing:\n{}", wrong.join("\n"));
}

/// The listing is in the render set every time a co-writer is turned off:
/// `disabled-co-writers` says how (omitted, or the switch written).
#[test]
fn a_disabled_co_writer_says_how_it_was_turned_off() {
    let root = overlay();
    let mut seen = 0;
    for t in targets(&root) {
        let r = render(&root, "chat-a", &[t.as_str()]);
        for c in r.json["targets"][0]["disabled-co-writers"].as_array().cloned().unwrap_or_default() {
            seen += 1;
            let how = c["how"].as_str().unwrap_or_default();
            assert!(how == "omitted" || how.starts_with("set "), "{}: {c}", r.label());
            assert!(c["touches"].as_array().is_some_and(|a| !a.is_empty()), "{}: {c}", r.label());
        }
    }
    assert!(seen > 0, "chat-a turns no co-writer off on any target");
}
