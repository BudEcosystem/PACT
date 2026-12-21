//! **The AIBrix renderer on the worked catalogue** (docs/102 §9.2, plan
//! §8.3): three examples against reviewed golden files, the prefill and
//! decode example rendered natively with a role each, a change that drains
//! given to every role, and the same render twice byte for byte.
//!
//! Goldens live in `tests/golden/aibrix/`, one per example: a summary of the
//! render (mode, what each earlier mode refused, losses, refusals, what thin
//! pieces carry, what is left out, co-writers turned off, ops) and the
//! objects, as `pact render --to` writes them. The revision label is written
//! `<revision>`: it moves with every record in the catalogue, which other
//! targets' records are part of. Re-bless with `PACT_BLESS=1` and review the
//! diff.
//!
//! Mutations, measured (each made in `targets/aibrix.rs`, seen to fail the
//! test named, and undone):
//! - `podGroupSize` written as the pod's devices instead of its pods →
//!   `the_worked_examples_render_as_their_goldens` (chat-b-pd's roles say 2);
//! - `hands-to` no longer read, so no step between two pools is routable →
//!   `the_prefill_and_decode_example_renders_natively_with_a_role_each`
//!   (native refused, staged chosen);
//! - the drain timeout not written → `a_change_that_drains_within_a_time_drains_every_role`;
//! - roles collected through a `HashMap` keyed by pool name →
//!   `a_render_is_the_same_every_time_and_from_any_copy` (the role order
//!   moved between two renders).

mod support;

use pact_render::targets::aibrix::{AUTOSCALER, Aibrix};
use pact_render::{Body, Mode, Phase, Piece, RenderSet, TargetRecord, yaml};
use serde_json::{Value, json};
use support::*;

fn aibrix_record(c: &pact_loader::serving::Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "aibrix").expect("records/render-targets/aibrix.yaml")
}

/// The pieces the deployment's cluster's profile runs, as `pact render` reads them.
fn profile_of(rd: &pact_render::ResolvedDeployment) -> Vec<Piece> {
    rd.cluster
        .profile
        .as_ref()
        .map(|p| p.runs.iter().filter_map(|r| Piece::from_word(r)).collect())
        .unwrap_or_default()
}

fn render_example(c: &pact_loader::serving::Checked, d: &str, mode: Option<Mode>) -> RenderSet {
    let (rd, lock) = compile(c, d);
    let req = request("aibrix", &Aibrix, aibrix_record(c), mode);
    render(&rd, &lock, &[req], &profile_of(&rd))
}

fn manifest(set: &RenderSet) -> &Value {
    match &set.targets[0].objects[0].body {
        Body::Manifest(v) => v,
        Body::Text { .. } => panic!("a StormService is a manifest"),
    }
}

/// The golden text of one render.
fn golden_text(set: &RenderSet) -> String {
    let t = &set.targets[0];
    let summary = json!({
        "deployment": set.deployment,
        "target": t.target,
        "mode": t.mode.word(),
        "why-not": t.why_not.iter().map(|(m, rs)| json!({
            "mode": m.word(),
            "refusals": rs.iter().map(|r| format!("{} at {}", r.rule, r.path.clone().unwrap_or_default())).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "loses": t.loses,
        "refusals": t.refusals.iter().map(|r| json!({"rule": r.rule, "path": r.path, "fact": r.fact})).collect::<Vec<_>>(),
        "carried-by": t.carried.iter().map(|c| format!("{} by the {}", c.path, c.by.word())).collect::<Vec<_>>(),
        "unrendered": t.unrendered.iter().map(|u| u.path.clone()).collect::<Vec<_>>(),
        "disabled-co-writers": t.disabled_co_writers.iter().map(|c| format!("{}: {}", c.name, c.how)).collect::<Vec<_>>(),
        "ops": t.ops.iter().map(|o| format!("{} {}", o.phase.word(), o.object)).collect::<Vec<_>>(),
    });
    let mut out = yaml::emit(&summary);
    for o in &t.objects {
        if let Body::Manifest(v) = &o.body {
            out.push_str("---\n");
            out.push_str(&yaml::emit(v));
        }
    }
    out.replace(&set.revision, "<revision>")
}

fn check_golden(name: &str, text: &str) {
    let path = repo().join("crates/pact-render/tests/golden/aibrix").join(format!("{name}.yaml"));
    if std::env::var("PACT_BLESS").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (bless with PACT_BLESS=1)", path.display()));
    if want != text {
        let diff: Vec<String> = want
            .lines()
            .zip(text.lines())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(8)
            .map(|(i, (a, b))| format!("line {}:\n  golden: {a}\n  now:    {b}", i + 1))
            .collect();
        panic!(
            "{} differs from the render ({} lines against {}):\n{}\nRe-bless with PACT_BLESS=1 and review the diff.",
            path.display(),
            want.lines().count(),
            text.lines().count(),
            diff.join("\n")
        );
    }
}

#[test]
fn the_worked_examples_render_as_their_goldens() {
    let c = example();
    for d in ["chat-a", "chat-pp2", "chat-b-pd"] {
        check_golden(d, &golden_text(&render_example(&c, d, None)));
    }
}

#[test]
fn the_prefill_and_decode_example_renders_natively_with_a_role_each() {
    let c = example();
    let record = aibrix_record(&c);
    let set = render_example(&c, "chat-b-pd", None);
    let t = &set.targets[0];
    assert_eq!(t.mode, Mode::Native, "why not: {:#?}", t.why_not);
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.len(), 1, "one StormService per deployment");
    let m = manifest(&set);
    // A ratio with room in it: one RoleSet, each role scaled on its own.
    assert_eq!(m.pointer("/spec/mode"), Some(&json!(record.spelling("scaling", "bounded", "mode").unwrap())));
    assert_eq!(m.pointer("/spec/replicas"), Some(&json!(1)));
    assert_eq!(m.pointer("/spec/updateStrategy/type"), Some(&json!(record.spelling("scaling", "bounded", "update-strategy").unwrap())));
    let roles = m.pointer("/spec/template/spec/roles").and_then(Value::as_array).unwrap();
    let role_key = record.spelling("pod-labels", "role", "key").unwrap();
    let labels: Vec<(String, String, String)> = roles
        .iter()
        .map(|r| {
            let l = &r["template"]["metadata"]["labels"];
            (r["name"].as_str().unwrap().to_string(), l["pact/pool"].as_str().unwrap().to_string(), l[role_key].as_str().unwrap_or("").to_string())
        })
        .collect();
    let prefill = record.spelling("work-kinds", "prefill", "role-name").unwrap();
    let decode = record.spelling("work-kinds", "decode", "role-name").unwrap();
    assert_eq!(
        labels,
        [(prefill.into(), "readers".into(), prefill.into()), (decode.into(), "writers".into(), decode.into())],
        "a role per pool, named and labelled by its work kind's spelling"
    );
    for r in roles {
        assert_eq!(r["replicas"], json!(1), "each role starts at its pool's at-least");
        assert_eq!(r["podGroupSize"], json!(1), "one pod per member");
    }
    // The step and its hand-off are the gateway's own; nothing walks them.
    for read in ["route.then.read-prompt->write-answer.carries", "hand-offs.kv.on-failure", "hand-offs.kv.stale-at-most", "replicas.pools.readers.at-least"] {
        assert!(t.reads.iter().any(|r| r == read), "{read} is read: {:#?}", t.reads);
    }
    assert!(!t.carried.iter().any(|c| c.path.starts_with("route.then")), "{:#?}", t.carried);
    // Counts past at-least are the controller's; the autoscaler is off.
    assert!(t.carried.iter().any(|c| c.path == "replicas.ratio" && c.by == Piece::Controller));
    assert!(t.disabled_co_writers.iter().any(|c| c.name == AUTOSCALER && c.how == "omitted"));
    // Built, then a verify op with no condition: no status field is evidenced.
    let phases: Vec<(Phase, bool)> = t.ops.iter().map(|o| (o.phase, o.condition.is_some())).collect();
    assert_eq!(phases, [(Phase::Build, false), (Phase::Verify, false)]);
    assert_eq!(
        t.ops[0].disturbs,
        ["chat-b-pd#pool/readers/unit", "chat-b-pd#pool/writers/unit"],
        "a first build disturbs every role's unit, and no other"
    );
}

#[test]
fn a_change_that_drains_within_a_time_drains_every_role() {
    let c = example();
    let set = render_example(&c, "listen", None);
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    let roles = manifest(&set).pointer("/spec/template/spec/roles").and_then(Value::as_array).unwrap();
    assert!(!roles.is_empty());
    for r in roles {
        assert_eq!(r.pointer("/drain/timeoutSeconds"), Some(&json!(120)), "{r:#}");
    }
    for read in ["changes.replace.in-flight", "changes.replace.drain-within"] {
        assert!(t.reads.iter().any(|r| r == read), "{read}: {:#?}", t.reads);
    }
    // A change with no bound on its drain is the engine agent's, and no role
    // is given a drain.
    let pd = render_example(&c, "chat-b-pd", None);
    assert!(pd.targets[0].carried.iter().any(|c| c.path == "changes.replace-role" && c.by == Piece::EngineAgent));
    let pd_roles = manifest(&pd).pointer("/spec/template/spec/roles").and_then(Value::as_array).unwrap();
    assert!(pd_roles.iter().all(|r| r.get("drain").is_none()));
}

#[test]
fn a_render_is_the_same_every_time_and_from_any_copy() {
    let c = example();
    let once = render_example(&c, "chat-b-pd", None).to_json();
    for _ in 0..8 {
        assert_eq!(once, render_example(&c, "chat-b-pd", None).to_json());
    }
    // A copy of the catalogue somewhere else, its files written in reverse
    // name order, renders the same bytes.
    let dir = fresh("aibrix-copy");
    copy_reversed(&repo().join("examples/serving"), &dir);
    let copied = checked(&as_utf8(&dir));
    assert!(!copied.diags.has_errors(), "{}", copied.diags.render());
    let there = render_example(&copied, "chat-b-pd", None).to_json();
    assert_eq!(serde_json::to_string(&once).unwrap(), serde_json::to_string(&there).unwrap());
}

fn copy_reversed(src: &std::path::Path, dst: &std::path::Path) {
    std::fs::create_dir_all(dst).unwrap();
    let mut entries: Vec<_> = std::fs::read_dir(src).unwrap().flatten().collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
    for e in entries {
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy_reversed(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}
