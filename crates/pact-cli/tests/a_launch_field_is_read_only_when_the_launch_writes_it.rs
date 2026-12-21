//! **A launch field is read only when the launch writes it** (docs/102 §6.3
//! "no backend default survives rendering", §15 test 13).
//!
//! Some fields of a pool reach the engine only through its launch: how its
//! unit splits on each parallel axis (`unit.parallel.<axis>`), the model it
//! loads (`models`), and the works it runs (`runs`, `can-run`, and each
//! work's `kind`). A target that starts the engine without them leaves the
//! engine to its own default — the same `serve --devices 4` whatever the
//! layout, both halves of a prompt/answer split serving both. So a target
//! counts such a field as read only when a value of the assembled launch was
//! filled from it (`parallel.<axis>`, `model.name` on a pool of one model,
//! the engine's `launch.runs-only.<kind>`); otherwise the field is left out,
//! and a never one is refused.
//!
//! Mutation, measured: emptying `Assembled::unwritten` (so every launch
//! field counts as read by pattern, as before) fails the three tests that
//! leave a field out; taking `parallel.tp`/`parallel.pp` back out of
//! token-engine-a's launch fails the first, which then renders both layouts
//! byte-identical.

mod render_support;
mod serving_support;

use render_support::*;

/// Every target that starts pools, for the catalogue at `root`: those that
/// read some pool's engine when they render `deployment`.
fn starting(root: &std::path::Path, deployment: &str) -> Vec<String> {
    targets(root)
        .into_iter()
        .filter(|t| {
            let r = render(root, deployment, &[t.as_str()]);
            r.said.iter().any(|s| s.reads.iter().any(|x| x.starts_with("pools.") && x.ends_with(".engine")))
        })
        .collect()
}

/// The objects one target wrote, with the revision label's value taken out
/// (it is the digest of the inputs, which any edit changes).
fn objects_without_revision(r: &Rendered, target: &str) -> String {
    let revision = r.json["revision"].as_str().unwrap_or_default().to_string();
    let text = r.target(target).objects_text();
    if revision.is_empty() { text } else { text.replace(&revision, "REVISION") }
}

#[test]
fn a_layout_reaches_the_engine_and_two_layouts_render_apart() {
    let root = overlay();
    let swapped = overlay_edited(&[("deployments/chat-pp2/deployment.yaml", "tp: 4, pp: 2", "tp: 2, pp: 4")]);
    let ts = starting(&root, "chat-pp2");
    assert!(ts.len() >= 3, "chat-pp2 starts on too few targets: {ts:?}");
    for t in &ts {
        let a = render(&root, "chat-pp2", &[t.as_str()]);
        let b = render(&swapped, "chat-pp2", &[t.as_str()]);
        if !a.ok() || !b.ok() {
            continue;
        }
        let said = a.target(t);
        assert!(
            said.reads.iter().any(|r| r == "pools.stages.unit.parallel.pp"),
            "{t} renders chat-pp2 and does not read its pipeline axis: {:?}",
            said.reads
        );
        assert_ne!(
            objects_without_revision(&a, t),
            objects_without_revision(&b, t),
            "{t} renders tp 4 × pp 2 and tp 2 × pp 4 the same: the layout never reaches the engine"
        );
    }
}

#[test]
fn an_axis_the_launch_does_not_name_is_never_read() {
    let launch_a = "--tp, parallel.tp, --pp, parallel.pp]";
    let root = overlay_edited(&[
        ("engines/token-engine-a.yaml", launch_a, "--tp, parallel.tp]"),
        ("engines/token-engine-a.yaml", launch_a, "--tp, parallel.tp]"),
    ]);
    for t in targets(&root) {
        let r = render(&root, "chat-pp2", &[t.as_str()]);
        for said in &r.said {
            assert!(
                !said.reads.iter().any(|x| x == "pools.stages.unit.parallel.pp"),
                "{t} counts the pipeline axis read though nothing it starts names it"
            );
        }
        let refused = r.said.iter().any(|s| s.refuses("pools.stages.unit.parallel.pp"));
        let starts = r.said.iter().any(|s| s.reads.iter().any(|x| x == "pools.stages.engine"));
        assert!(!starts || refused || !r.ok(), "{t} starts chat-pp2 with its pipeline axis left to the engine, and refuses nothing");
        if starts {
            assert!(refused, "{t} starts chat-pp2 and does not refuse pools.stages.unit.parallel.pp: {:?}", r.stderr);
        }
    }
}

#[test]
fn a_pool_of_one_kind_of_work_is_told_so_or_refused() {
    let root = overlay();
    let ts = starting(&root, "chat-b-pd");
    assert!(!ts.is_empty());
    for t in &ts {
        let r = render(&root, "chat-b-pd", &[t.as_str()]);
        let said = r.target(t);
        if said.reads.iter().any(|x| x == "pools.readers.runs") {
            let text = said.objects_text();
            assert!(text.contains("prefill") && text.contains("decode"), "{t} reads both pools' works and tells neither engine its role");
        }
    }
    let bare = overlay_edited(&[(
        "engines/token-engine-b.yaml",
        "  runs-only:\n    prefill: [--role, prefill]\n    decode: [--role, decode]\n",
        "",
    )]);
    for t in &ts {
        let r = render(&bare, "chat-b-pd", &[t.as_str()]);
        let said = r.target(t);
        for field in ["pools.readers.runs", "pools.writers.runs", "work.read-prompt.kind"] {
            assert!(!said.reads.iter().any(|x| x == field), "{t} counts {field} read with no `runs-only` to start it by");
        }
        assert!(
            r.said.iter().any(|s| s.refuses("pools.readers.runs")),
            "{t} starts a prompt-only pool as an engine serving every kind of work, and refuses nothing"
        );
    }
}

#[test]
fn a_second_model_is_refused_not_dropped() {
    let root = overlay_edited(&[("deployments/chat-a/deployment.yaml", "models: [chat-model-a]", "models: [chat-model-a, decision-model-a]")]);
    let c = compile(&root, "chat-a");
    assert!(c.fields.iter().any(|f| f.path == "pools.together.models" && f.never));
    for t in targets(&root) {
        let r = render(&root, "chat-a", &[t.as_str()]);
        for said in &r.said {
            assert!(
                !said.reads.iter().any(|x| x == "pools.together.models"),
                "{t} counts both models read though the engine is started with one"
            );
        }
        let starts = r.said.iter().any(|s| s.reads.iter().any(|x| x == "pools.together.engine"));
        if starts {
            assert!(
                r.said.iter().any(|s| s.refuses("pools.together.models")),
                "{t} starts chat-a with decision-model-a dropped and refuses nothing: {}",
                r.stderr
            );
        }
    }
}

/// `parallel.<axis>` names an axis the engine lists, and `runs-only` a kind
/// of work it lists: otherwise nothing would fill it in, or start a member
/// with it.
#[test]
fn a_layout_reference_and_a_runs_only_entry_name_what_the_engine_lists() {
    use serving_support::{assert_clean, assert_refused, check, example};
    assert_clean(&check(example()));
    let axis = serving_support::edited_example(&[("engines/token-engine-a.yaml", "--pp, parallel.pp]", "--pp, parallel.pq]")]);
    assert_refused(&check(&axis), "serving/a-name-for-nothing");
    let kind = serving_support::edited_example(&[("engines/token-engine-b.yaml", "    decode: [--role, decode]", "    decodes: [--role, decode]")]);
    let out = check(&kind);
    assert_refused(&out, "serving/a-name-for-nothing");
    assert!(out.stdout.contains("runs-only.decodes"), "the refusal names the entry:\n{}", out.stdout);
}
