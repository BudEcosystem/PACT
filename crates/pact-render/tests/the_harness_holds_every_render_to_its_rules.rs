//! **Every rule of the render harness** (plan §5.4), driven by a renderer made
//! up for tests (`support/probe.rs`) over `examples/serving`'s `chat-a`.
//!
//! The hole each test closes: a renderer is target code nobody reviews as a
//! design change, and without the harness it could read a field it was not
//! given, leave a failure policy to a target's default, carry a field by a
//! piece the site does not run, leave a target's own autoscaler writing beside
//! `pact`, or bind a research deployment — and nothing would say so.
//!
//! Mutations, measured (each made in `crates/pact-render/src/harness.rs`, each
//! failing the test named):
//! - `cover` skipping `never` fields (the refusal becomes an unrendered entry):
//!   `a_never_field_nothing_writes_refuses_the_render` and
//!   `a_refusal_is_a_diagnostic_at_the_line_of_its_field`;
//! - the `w.unrendered` loop over never fields deleted:
//!   `a_never_field_a_renderer_leaves_out_is_refused`;
//! - `profile.contains(&c.by)` replaced by `true`:
//!   `a_field_carried_by_a_piece_the_site_does_not_run_is_refused`;
//! - `!disabled.contains(..)` replaced by `false`:
//!   `a_co_writer_left_writing_refuses_the_render`;
//! - `research(resolved)` replaced by `None`:
//!   `a_research_deployment_is_never_bound`;
//! - `chosen.loses = loses` replaced by the record's `loses` alone:
//!   `a_target_falls_back_to_its_next_mode_and_says_what_it_loses`;
//! - the `carries` test of `finish` removed (a read never held to its
//!   mode): `a_read_the_mode_does_not_carry_is_refused`.

mod support;

use pact_render::harness::{CO_WRITER, OUTSIDE_THE_MODE, RESEARCH, THIN_PIECE, UNRENDERABLE, assign};
use pact_render::{Lock, Mode, Phase, Piece, Refusal, Slice, TargetKind, Writer, names};
use serde_json::json;
use support::probe::{Probe, RECORD};
use support::*;

const BOTH: &[Mode] = &[Mode::Native, Mode::Staged];

fn probe(script: support::probe::Script) -> Probe {
    Probe {
        id: "probe",
        kind: TargetKind::Workload,
        modes: BOTH,
        script,
    }
}

fn nothing(_: &Slice, _: &Lock, _: Mode, _: &mut Writer) {}

/// One object per pool, everything a pool is read, its replicas written and
/// the record's scaler turned off; the route and the replicas' signal carried.
fn whole(s: &Slice, lock: &Lock, _: Mode, w: &mut Writer) {
    for pool in &s.resolved.pools {
        let name = names::object_name(s.record, &s.resolved.deployment, Some(&pool.name), None);
        let mut d = w.draft("workload", &name);
        if let Some(n) = pool.replicas.as_ref().and_then(|r| r.at_least) {
            w.set(&mut d, "replicas", &[], json!(n));
        }
        w.set(&mut d, "scaler-off", &[], json!("true"));
        w.disabled("scaler");
        let id = w.finish(d, "workload", &name, &format!("{name}.yaml"));
        w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        w.read(&format!("pools.{}", pool.name));
        w.read(&format!("replicas.pools.{}", pool.name));
        let _ = lock;
    }
    w.read("work");
    w.carried("route.admits", Piece::Gateway, "the gateway lets requests in");
    for f in ["route.then", "route.answers-from", "route.when-the-picker-is-down", "route.starts-at", "route.chooses-by"] {
        w.carried(f, Piece::Walker, "the walker takes each request through the route");
    }
}

fn chat_a() -> (pact_render::ResolvedDeployment, Lock) {
    compile(&example(), "chat-a")
}

fn rules(t: &pact_render::Rendered) -> Vec<(&'static str, Option<String>)> {
    t.refusals.iter().map(|r| (r.rule, r.path.clone())).collect()
}

#[test]
fn fields_go_to_the_first_target_whose_mode_carries_them() {
    let (rd, _) = chat_a();
    let p = probe(nothing);
    let narrow = record("narrow", &RECORD.replace(r#"native: {carries: ["pools.*", "work.*", "replicas.**"], loses: []}"#, r#"native: {carries: ["work.*"], loses: []}"#));
    let set = [request("narrow", &p, narrow, None), request("wide", &p, record("wide", RECORD), None)];
    let given = assign(&rd, &set);
    assert!(given[0].contains("work.read-prompt.kind"), "{:?}", given[0]);
    assert!(!given[0].iter().any(|f| f.starts_with("pools.")));
    assert!(given[1].contains("pools.together.engine"));
    assert!(!given[1].iter().any(|f| f.starts_with("work.")), "the first target took the work");
    assert!(!given.iter().flatten().any(|f| f.starts_with("expects.") || f == "cluster"), "the compiler's own fields go to no target");
}

#[test]
fn a_whole_render_covers_every_field_and_refuses_nothing() {
    let (rd, lock) = chat_a();
    let p = probe(whole);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), None)], &every_piece());
    let t = &set.targets[0];
    assert!(t.refusals.is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.mode, Mode::Native);
    assert!(t.reads.contains(&"pools.together.engine".to_string()));
    assert_eq!(t.disabled_co_writers.len(), 1);
    // Best-effort fields nothing wrote are listed, the compiler's own are not.
    assert!(t.unrendered.iter().any(|u| u.path == "promises.statistic" && u.why == "no target in this set writes it"), "{:?}", t.unrendered);
    assert!(!t.unrendered.iter().any(|u| u.path.starts_with("expects.") || u.path == "uses"));
}

#[test]
fn a_never_field_nothing_writes_refuses_the_render() {
    let (rd, lock) = chat_a();
    let p = probe(nothing);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    let t = &set.targets[0];
    let refused = rules(t);
    for never in ["pools.together.engine", "pools.together.precision", "route.when-the-picker-is-down", "route.admits.memory-under"] {
        assert!(refused.contains(&(UNRENDERABLE, Some(never.to_string()))), "{never}: {refused:?}");
    }
    assert!(t.unrendered.iter().any(|u| u.path == "pools.together.speaks.tool-calls"), "a best-effort field is unrendered");
    assert!(!refused.iter().any(|(_, p)| p.as_deref() == Some("pools.together.speaks.tool-calls")));
    assert!(set.refused());
}

#[test]
fn a_never_field_a_renderer_leaves_out_is_refused() {
    fn leaves_out(s: &Slice, l: &Lock, m: Mode, w: &mut Writer) {
        whole(s, l, m, w);
        w.unrendered("pools.together.engine", "the target picks its own build");
    }
    let (rd, lock) = chat_a();
    let p = probe(leaves_out);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    assert!(rules(&set.targets[0]).contains(&(UNRENDERABLE, Some("pools.together.engine".to_string()))));
}

#[test]
fn a_field_carried_by_a_piece_the_site_does_not_run_is_refused() {
    let (rd, lock) = chat_a();
    let p = probe(whole);
    let req = || request("probe", &p, record("probe", RECORD), Some(Mode::Native));
    let no_walker: Vec<Piece> = every_piece().into_iter().filter(|x| *x != Piece::Walker).collect();
    let set = render(&rd, &lock, &[req()], &no_walker);
    let refused = rules(&set.targets[0]);
    assert!(refused.contains(&(THIN_PIECE, Some("route.then".to_string()))), "{refused:?}");

    // A piece the site runs, holding a field its `carriers:` row does not.
    fn wrong_piece(s: &Slice, l: &Lock, m: Mode, w: &mut Writer) {
        whole(s, l, m, w);
        w.carried("promises.statistic", Piece::Walker, "the walker measures nothing");
        w.carried("promises.first-reply-within", Piece::Observer, "the observer measures it");
    }
    let p = probe(wrong_piece);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    let refused = rules(&set.targets[0]);
    assert!(refused.contains(&(THIN_PIECE, Some("promises.statistic".to_string()))), "{refused:?}");
    assert!(!refused.iter().any(|(_, p)| p.as_deref() == Some("promises.first-reply-within")), "{refused:?}");
}

#[test]
fn a_co_writer_left_writing_refuses_the_render() {
    fn leaves_it(s: &Slice, _: &Lock, _: Mode, w: &mut Writer) {
        w.read("replicas.pools");
        let _ = s;
    }
    fn says_but_does_not_set(s: &Slice, _: &Lock, _: Mode, w: &mut Writer) {
        w.read("replicas.pools");
        w.disabled("scaler");
        let _ = s;
    }
    let (rd, lock) = chat_a();
    for script in [leaves_it as support::probe::Script, says_but_does_not_set] {
        let p = probe(script);
        let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
        assert!(set.targets[0].refusals.iter().any(|r| r.rule == CO_WRITER), "{:?}", rules(&set.targets[0]));
    }
    let p = probe(whole);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    assert!(!set.targets[0].refusals.iter().any(|r| r.rule == CO_WRITER));
    assert_eq!(set.targets[0].disabled_co_writers[0].how, "set scaler-off to true");
}

#[test]
fn a_target_falls_back_to_its_next_mode_and_says_what_it_loses() {
    fn native_refuses(s: &Slice, l: &Lock, m: Mode, w: &mut Writer) {
        whole(s, l, m, w);
        if m == Mode::Native {
            w.refuse(Refusal::new("serving/a-target-that-cannot-carry-it", "pool 'together' needs a router", "one", "none", "Use staged."));
        } else {
            w.unrendered("pools.together.speaks", "a stage has no reader setting");
        }
    }
    let (rd, lock) = chat_a();
    let p = probe(native_refuses);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), None)], &every_piece());
    let t = &set.targets[0];
    assert_eq!(t.mode, Mode::Staged);
    assert_eq!(t.why_not.len(), 1);
    assert_eq!(t.why_not[0].0, Mode::Native);
    assert!(t.why_not[0].1[0].fact.contains("router"));
    assert!(t.loses.contains(&"one object per pool, with nothing between them".to_string()), "{:?}", t.loses);
    assert!(t.loses.iter().any(|l| l.starts_with("pools.together.speaks.tool-calls: unrendered")), "{:?}", t.loses);

    // Asked for one mode, only that mode is tried.
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    assert_eq!(set.targets[0].mode, Mode::Native);
    assert!(set.targets[0].why_not.is_empty() && set.refused());
}

#[test]
fn a_research_deployment_is_never_bound() {
    fn would_write(s: &Slice, l: &Lock, m: Mode, w: &mut Writer) {
        whole(s, l, m, w);
    }
    let (mut rd, lock) = chat_a();
    rd.pools[0].engine.kind = "research".to_string();
    let p = probe(would_write);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    let t = &set.targets[0];
    assert!(t.refusals.iter().any(|r| r.rule == RESEARCH), "{:?}", rules(t));
    assert!(t.objects.is_empty(), "nothing is written for a research deployment");
}

#[test]
fn a_refusal_is_a_diagnostic_at_the_line_of_its_field() {
    let (rd, lock) = chat_a();
    let p = probe(nothing);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    let ds = set.diagnostics("examples/serving/");
    let engine = ds
        .iter()
        .find(|d| d.rule == UNRENDERABLE && d.message.contains("'pools.together.engine'"))
        .expect("the engine line is refused");
    assert_eq!(engine.span.file.as_str(), "examples/serving/deployments/chat-a/deployment.yaml");
    assert!(engine.span.line > 1);
    assert!(!engine.fix.is_empty());
}

#[test]
fn a_gateway_renders_first_and_its_labels_reach_the_workloads() {
    fn wants(_: &Slice, _: &Lock, _: Mode, w: &mut Writer) {
        w.want_pod_label("together", "example.test/role", "both");
    }
    fn sees(s: &Slice, l: &Lock, m: Mode, w: &mut Writer) {
        whole(s, l, m, w);
        let labels = names::pod_labels(s.resolved, l, "together", &s.wanted_pod_labels);
        if !labels.iter().any(|(k, v)| k == "example.test/role" && v == "both") {
            w.refuse(Refusal::new("serving/a-target-that-cannot-carry-it", "the label did not arrive", "", "", ""));
        }
    }
    let (rd, lock) = chat_a();
    let gateway = Probe {
        id: "probe",
        kind: TargetKind::Gateway,
        modes: BOTH,
        script: wants,
    };
    let workload = probe(sees);
    let set = render(
        &rd,
        &lock,
        &[request("workload", &workload, record("workload", RECORD), Some(Mode::Native)), request("gateway", &gateway, record("gateway", RECORD), Some(Mode::Native))],
        &every_piece(),
    );
    assert!(!set.targets[0].refusals.iter().any(|r| r.fact.contains("did not arrive")));
    assert_eq!(set.targets[0].target, "workload", "the set is reported in the order asked");
}

#[test]
fn a_render_is_the_same_twice_and_its_lists_are_sorted() {
    fn backwards(s: &Slice, _: &Lock, _: Mode, w: &mut Writer) {
        for name in ["zeta", "alpha", "mid"] {
            let d = w.draft("workload", name);
            let id = w.finish(d, "workload", name, &format!("{name}.yaml"));
            w.op(&id, if name == "alpha" { Phase::Shift } else { Phase::Build }, vec![]);
        }
        w.unrendered("promises.statistic", "b");
        w.unrendered("promises.per-word-under", "a");
        let _ = s;
    }
    let (rd, lock) = chat_a();
    let p = probe(backwards);
    let go = || render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    let (a, b) = (go(), go());
    assert_eq!(a.to_json().to_string(), b.to_json().to_string());
    let names: Vec<&str> = a.targets[0].objects.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["mid", "zeta", "alpha"], "build before shift, then by name");
    let phases: Vec<Phase> = a.targets[0].ops.iter().map(|o| o.phase).collect();
    assert!(phases.windows(2).all(|p| p[0] <= p[1]));
    let paths: Vec<&str> = a.targets[0].unrendered.iter().map(|u| u.path.as_str()).collect();
    let mut sorted = paths.clone();
    sorted.sort();
    assert_eq!(paths, sorted);
}

/// A renderer that reads a field its record's mode does not say it carries:
/// the record and the renderer disagree, and the render is refused on that
/// field, under its own rule.
#[test]
fn a_read_the_mode_does_not_carry_is_refused() {
    fn reads_the_route(s: &Slice, l: &Lock, m: Mode, w: &mut Writer) {
        whole(s, l, m, w);
        w.read("route.admits.memory-under");
    }
    let (rd, lock) = chat_a();
    let p = probe(reads_the_route);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    let t = &set.targets[0];
    let outside: Vec<&Refusal> = t.refusals.iter().filter(|r| r.rule == OUTSIDE_THE_MODE).collect();
    assert_eq!(outside.len(), 1, "{:#?}", t.refusals);
    assert_eq!(outside[0].path.as_deref(), Some("route.admits.memory-under"));
    assert!(outside[0].action.contains("modes.native.carries"), "{}", outside[0].action);
    // The same render reading only what its mode carries is not refused so.
    let p = probe(whole);
    let set = render(&rd, &lock, &[request("probe", &p, record("probe", RECORD), Some(Mode::Native))], &every_piece());
    assert!(!set.targets[0].refusals.iter().any(|r| r.rule == OUTSIDE_THE_MODE));
}
