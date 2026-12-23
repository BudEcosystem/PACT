//! **Describe honesty** (plan §5.3, §11): every built-in renderer writes only
//! through slots its record (or its substrate's) lists, says in `describe()`
//! every slot it uses, puts no value in an object that no slot wrote, and
//! uses every slot its record lists in some render of the worked catalogue —
//! so no record cites a field nothing writes.
//!
//! Until a renderer is built in, the loop over `renderers()` checks nothing;
//! the machinery is held here to the test renderer (`support/probe.rs`), and
//! a raw write is shown to be caught.
//!
//! Mutations, measured: a `spec.raw` leaf put into a rendered object by hand
//! (a raw path, through no slot) is reported by
//! `the_machinery_catches_a_raw_write`; a record slot no script uses is
//! reported as a dead citation by `the_machinery_catches_a_dead_citation`.

mod support;

use std::collections::BTreeSet;

use pact_loader::serving::Checked;
use pact_render::{Body, Lock, Mode, Phase, Renderer, Slice, TargetKind, TargetRecord, Writer, kube, launch, names};
use serde_json::json;
use support::probe::{Probe, RECORD};
use support::*;

fn leaves(v: &serde_json::Value, at: String, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(m) if !m.is_empty() => m.iter().for_each(|(k, x)| leaves(x, if at.is_empty() { k.clone() } else { format!("{at}.{k}") }, out)),
        serde_json::Value::Array(a) if !a.is_empty() => a.iter().enumerate().for_each(|(i, x)| leaves(x, format!("{at}.{i}"), out)),
        _ => out.push(at),
    }
}

/// Everything dishonest about `renderer` on `record`, over every deployment
/// of the worked catalogue in every mode it has.
fn dishonesty(renderer: &dyn Renderer, record: &TargetRecord, substrate: Option<&TargetRecord>) -> Vec<String> {
    dishonesty_over(renderer, &[(&example(), record.clone())], substrate)
}

/// The same over several catalogues, each with its reading of the one record:
/// a slot is a dead citation when no render of any of them writes it.
fn dishonesty_over(renderer: &dyn Renderer, over: &[(&Checked, TargetRecord)], substrate: Option<&TargetRecord>) -> Vec<String> {
    let mut out = Vec::new();
    let mut used_anywhere: BTreeSet<String> = BTreeSet::new();
    for (c, record) in over {
        out.extend(raw_writes(renderer, c, record, substrate, &mut used_anywhere));
    }
    let record = &over[0].1;
    for slot in record.slots.keys() {
        if !used_anywhere.contains(&format!("{}:{slot}", record.name)) {
            out.push(format!("{}: slot {slot} is cited and nothing writes it", record.file));
        }
    }
    out
}

/// Every write of `renderer` over `c` that no slot, or no word of
/// `describe()`, accounts for; the slots it used go into `used_anywhere`.
fn raw_writes(renderer: &dyn Renderer, c: &Checked, record: &TargetRecord, substrate: Option<&TargetRecord>, used_anywhere: &mut BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let described = match renderer.describe(record) {
        Ok(d) => d,
        Err(rs) => return rs.iter().map(|r| format!("{}: describe refused: {}", record.name, r.message())).collect(),
    };
    let names: Vec<String> = c.catalogue().deployments().unwrap().keys().cloned().collect();
    for d in names {
        let (rd, lock) = compile(c, &d);
        for mode in renderer.modes() {
            let req = pact_render::Request {
                target: record.name.clone(),
                renderer,
                record: record.clone(),
                substrate: substrate.cloned(),
                mode: Some(*mode),
            };
            let set = render(&rd, &lock, &[req], &every_piece());
            let t = &set.targets[0];
            for used in &t.slots_used {
                let (who, slot) = used.split_once(':').unwrap_or(("", used));
                let listed = (who == record.name && record.slots.contains_key(slot)) || substrate.is_some_and(|s| who == s.name && s.slots.contains_key(slot));
                if !listed {
                    out.push(format!("{d}/{}: wrote slot {used}, which no record lists", mode.word()));
                }
                // A target and its substrate may share a name; a slot the
                // substrate lists is the substrate's.
                let of_substrate = substrate.is_some_and(|s| who == s.name && s.slots.contains_key(slot));
                if who == record.name && !of_substrate && !described.slots.iter().any(|s| s == slot) {
                    out.push(format!("{d}/{}: wrote slot {slot}, which describe() does not say", mode.word()));
                }
                used_anywhere.insert(format!("{who}:{slot}"));
            }
            for o in &t.objects {
                let Body::Manifest(v) = &o.body else { continue };
                let written = t.written.iter().find(|(id, _)| *id == o.id).map(|(_, w)| w.clone()).unwrap_or_default();
                let mut all = Vec::new();
                leaves(v, String::new(), &mut all);
                for leaf in all {
                    if !written.iter().any(|w| leaf == *w || leaf.starts_with(&format!("{w}."))) {
                        out.push(format!("{d}/{}: {} holds {leaf}, which no slot wrote", mode.word(), o.id));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn every_built_in_renderer_writes_only_what_its_record_lists() {
    let c = example();
    let cat = c.catalogue();
    let whole = checked(&as_utf8(&every_line("every-line")));
    assert!(!whole.diags.has_errors(), "{}", whole.diags.render());
    // A gateway's record says one way to tell deployments apart and one place
    // to send a request; the others it can say are records of their own.
    let hosts = every_line("every-line-hosts");
    let gateway = hosts.join("records/render-targets/llm-d.yaml");
    let text = std::fs::read_to_string(&gateway).unwrap();
    let one = "    match: {header: x-deployment}\n";
    assert!(text.contains(one));
    std::fs::write(&gateway, text.replace(one, "    match: {host-ends-with: models.example}\n    backend: {kind: Service, one-for: pool, port: \"8000\"}\n")).unwrap();
    let hosts = checked(&as_utf8(&hosts));
    assert!(!hosts.diags.has_errors(), "{}", hosts.diags.render());
    let mut found = Vec::new();
    for r in pact_render::renderers() {
        let records: Vec<TargetRecord> = cat
            .subject("render-targets")
            .into_iter()
            .flatten()
            .map(|(name, e)| TargetRecord::read("render-targets", name, &e.node))
            .filter(|rec| rec.renderer.as_deref() == Some(r.id()))
            .collect();
        assert!(!records.is_empty(), "renderer {} has a record in examples/serving", r.id());
        for rec in records {
            let substrate = rec.substrate.as_deref().and_then(|s| TargetRecord::from_catalogue(&cat, "substrates", s));
            let of = |c: &Checked| TargetRecord::from_catalogue(&c.catalogue(), "render-targets", &rec.name).unwrap();
            let over = [(&c, rec.clone()), (&whole, of(&whole)), (&hosts, of(&hosts))];
            found.extend(dishonesty_over(r, &over, substrate.as_ref()));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

fn honest_script(s: &Slice, lock: &Lock, _: Mode, w: &mut Writer) {
    for pool in &s.resolved.pools {
        let name = names::object_name(s.record, &s.resolved.deployment, Some(&pool.name), None);
        let mut d = w.draft("workload", &name);
        w.set(&mut d, "replicas", &[], json!(pool.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1)));
        w.set(&mut d, "scaler-off", &[], json!("true"));
        let a = launch::assemble(s.resolved, pool, s.record, s.substrate);
        let labels = names::pod_labels(s.resolved, lock, &pool.name, &[]);
        let pod = kube::pod_template(w, &kube::PodTemplate { rd: s.resolved, pool, launch: &a, role: kube::Role::Leader, class: None, labels: &labels });
        w.put(&mut d, "pod-template", &[], pod);
        let id = w.finish(d, "workload", &name, "w.yaml");
        w.op(&id, Phase::Build, vec![]);
        w.verify(&id, "ready", &[], "true");
    }
}

fn probe(script: support::probe::Script) -> Probe {
    Probe {
        id: "probe",
        kind: TargetKind::Workload,
        modes: &[Mode::Native],
        script,
    }
}

#[test]
fn the_machinery_passes_an_honest_renderer() {
    let p = probe(honest_script);
    let found = dishonesty(&p, &record("probe", RECORD), Some(&kubernetes()));
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn the_machinery_catches_a_raw_write() {
    // A manifest with a leaf no slot wrote: built here as the harness would
    // receive it from a renderer that wrote JSON of its own.
    let p = probe(honest_script);
    let (rd, lock) = compile(&example(), "chat-a");
    let req = pact_render::Request {
        target: "probe".into(),
        renderer: &p,
        record: record("probe", RECORD),
        substrate: Some(kubernetes()),
        mode: Some(Mode::Native),
    };
    let mut set = render(&rd, &lock, &[req], &every_piece());
    let t = &mut set.targets[0];
    if let Body::Manifest(v) = &mut t.objects[0].body {
        v["spec"]["raw"] = json!("written by hand");
    }
    let written = &t.written[0].1;
    let Body::Manifest(v) = &t.objects[0].body else { unreachable!() };
    let mut all = Vec::new();
    leaves(v, String::new(), &mut all);
    let raw: Vec<&String> = all.iter().filter(|l| !written.iter().any(|w| *l == w || l.starts_with(&format!("{w}.")))).collect();
    assert_eq!(raw, [&"spec.raw".to_string()]);
}

#[test]
fn the_machinery_catches_a_dead_citation() {
    let p = probe(honest_script);
    let with_dead = RECORD.replace("supplies:", "  never-written:\n    - {path: nowhere, read-from: \"unverified: a slot no script writes\"}\nsupplies:");
    let found = dishonesty(&p, &record("probe", &with_dead), Some(&kubernetes()));
    assert!(found.iter().any(|f| f.contains("slot never-written is cited and nothing writes it")), "{found:#?}");
}
