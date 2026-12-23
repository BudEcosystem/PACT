//! Shared by the Dynamo renderer's tests: the record from the worked
//! catalogue, the site's profile, temporary overlays of the catalogue, and
//! the golden files.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use pact_loader::serving::Checked;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::{Body, Mode, Piece, RenderSet, Rendered, TargetRecord, yaml};
use serde_json::{Value, json};

use super::support::*;

/// `records/render-targets/dynamo.yaml` of the catalogue `c`.
pub fn record_of(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "dynamo").expect("the catalogue has a dynamo record")
}

/// What the cluster's profile runs, as `pact render` reads it.
pub fn profile_of(rd: &ResolvedDeployment) -> Vec<Piece> {
    rd.cluster
        .profile
        .as_ref()
        .map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect())
        .unwrap_or_default()
}

/// Deployment `d` of `c` rendered on Dynamo, in `mode` (or by fallback),
/// for the site's own profile.
pub fn render_on(c: &Checked, d: &str, mode: Option<Mode>) -> (RenderSet, ResolvedDeployment, Lock) {
    let (rd, lock) = compile(c, d);
    let renderer = pact_render::renderer("dynamo").expect("dynamo is built in");
    let req = request("dynamo", renderer, record_of(c), mode);
    let set = render(&rd, &lock, &[req], &profile_of(&rd));
    (set, rd, lock)
}

pub fn target(set: &RenderSet) -> &Rendered {
    &set.targets[0]
}

/// Graph `i` of the render, past the objects written beside it (a ConfigMap).
pub fn manifest(t: &Rendered, i: usize) -> &Value {
    let graph = |o: &'_ pact_render::Object| matches!(&o.body, Body::Manifest(v) if v["spec"]["components"].is_array());
    match t.objects.iter().filter(|o| graph(o)).nth(i).map(|o| &o.body) {
        Some(Body::Manifest(v)) => v,
        _ => panic!("the render holds a graph {i}"),
    }
}

/// The components of graph `i`.
pub fn components(t: &Rendered, i: usize) -> &Vec<Value> {
    manifest(t, i)["spec"]["components"].as_array().expect("components")
}

pub fn component<'v>(t: &'v Rendered, i: usize, name: &str) -> &'v Value {
    components(t, i).iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no component {name}"))
}

/// A copy of `examples/serving` to change.
pub fn overlay(label: &str) -> PathBuf {
    let dir = fresh(label);
    copy_tree(&repo().join("examples/serving"), &dir);
    dir
}

/// Replace `from` by `to` in the file `rel` of the tree at `dir`; `from` must
/// be there.
pub fn edit(dir: &Path, rel: &str, from: &str, to: &str) {
    let path = dir.join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(text.contains(from), "{rel} holds {from:?}");
    std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
}

/// The tree as NOTES/requests-to-integration.md R-S5-1 and R-S5-2 would make
/// it, which `chat-pp2` needs on every Kubernetes target: its engine names
/// the port its leader listens on for the others (`serves: [control]`,
/// reached as `port:coordination` instead of `var:leader-port`, which no
/// target supplies), and site B runs the pieces of `pact` site A does. A tree
/// that has them already is left as it is.
pub fn pp2_tree(dir: &Path) {
    let engine = "engines/token-engine-a.yaml";
    if !std::fs::read_to_string(dir.join(engine)).unwrap().contains("serves: [control]") {
        edit(dir, engine, "  metrics: {number: 9400, serves: [metrics]}\n", "  metrics: {number: 9400, serves: [metrics]}\n  coordination: {number: 29500, serves: [control]}\n");
        edit(dir, engine, "\"var:leader-port\"", "\"port:coordination\"");
    }
    let cluster = "clusters/site-b/cluster.yaml";
    if !std::fs::read_to_string(dir.join(cluster)).unwrap().contains("profile:") {
        let text = std::fs::read_to_string(dir.join(cluster)).unwrap();
        std::fs::write(dir.join(cluster), format!("{text}profile: site\n")).unwrap();
    }
}

/// `chat-two`: chat-b-pd with its writers on a copy of the readers' engine
/// that this site runs as another Dynamo backend. Both pools write their
/// cache's page size and layout alike, so the writers are shown to read the
/// cache the readers hand on (V19).
pub fn with_two_engines(dir: &Path) {
    std::fs::copy(dir.join("engines/token-engine-b.yaml"), dir.join("engines/token-engine-c.yaml")).unwrap();
    std::fs::create_dir_all(dir.join("deployments/chat-two")).unwrap();
    std::fs::copy(dir.join("deployments/chat-b-pd/deployment.yaml"), dir.join("deployments/chat-two/deployment.yaml")).unwrap();
    edit(dir, "deployments/chat-two/deployment.yaml", "  writers:\n    engine: token-engine-b", "  writers:\n    engine: token-engine-c");
    let cache = "    runs-on: {devices: [{class: gpu-80g}]}\n    settings: {cache.block-size: \"16\", cache.layout: paged}\n";
    let text = std::fs::read_to_string(dir.join("deployments/chat-two/deployment.yaml")).unwrap();
    let text = text.replace("    runs-on: {devices: [{class: gpu-80g}]}\n", cache);
    std::fs::write(dir.join("deployments/chat-two/deployment.yaml"), text).unwrap();
    edit(
        dir,
        "records/render-targets/dynamo.yaml",
        "    token-engine-b: {backend-framework: vllm}\n",
        "    token-engine-b: {backend-framework: vllm}\n    token-engine-c: {backend-framework: sglang}\n",
    );
}

/// The site's profile without the walker.
pub fn without_a_walker(dir: &Path) {
    edit(dir, "records/profiles/site.yaml", "runs: [walker, engine-agent, controller, gateway, observer]", "runs: [engine-agent, controller, gateway, observer]");
}

/// The overlay at `dir`, loaded and checked clean.
pub fn checked_clean(dir: &Path) -> Checked {
    let c = checked(&as_utf8(dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// What a reviewer reads of a render: the mode, why earlier modes were not
/// chosen, what it loses, what it refused, what thin pieces carry, what it
/// leaves out, the co-writers it turned off and the ops; then each object.
/// The revision (the lock digest's head, which moves with every record and
/// renderer of the catalogue) is written `<revision>`, so the file holds what
/// this renderer decides.
pub fn reviewed(set: &RenderSet) -> String {
    let t = target(set);
    let refusal = |r: &pact_render::Refusal| json!({"rule": r.rule, "fact": r.fact, "path": r.path});
    let summary = json!({
        "target": t.target,
        "mode": t.mode.word(),
        "why-not": t.why_not.iter().map(|(m, rs)| json!({"mode": m.word(), "refusals": rs.iter().map(refusal).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "loses": t.loses,
        "refusals": t.refusals.iter().map(refusal).collect::<Vec<_>>(),
        "carried-by": t.carried.iter().map(|c| json!({"path": c.path, "by": c.by.word()})).collect::<Vec<_>>(),
        "unrendered": t.unrendered.iter().map(|u| u.path.clone()).collect::<Vec<_>>(),
        "disabled-co-writers": t.disabled_co_writers.iter().map(|c| json!({"name": c.name, "how": c.how})).collect::<Vec<_>>(),
        "ops": t.ops.iter().map(|o| json!({"id": o.id, "phase": o.phase.word(), "disturbs": o.disturbs, "condition": o.condition.as_ref().map(|c| json!({"path": c.path, "value": c.value}))})).collect::<Vec<_>>(),
    });
    let mut docs = vec![summary];
    for o in &t.objects {
        match &o.body {
            Body::Manifest(v) => docs.push(v.clone()),
            Body::Text { .. } => panic!("this target writes manifests alone"),
        }
    }
    yaml::emit_all(&docs).replace(&set.revision, "<revision>")
}

/// Hold `text` to `tests/golden/dynamo/<name>.yaml`; `PACT_BLESS=1` writes it.
pub fn golden(name: &str, text: &str) {
    let dir = repo().join("crates/pact-render/tests/golden/dynamo");
    let path = dir.join(format!("{name}.yaml"));
    if std::env::var_os("PACT_BLESS").is_some() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (bless with PACT_BLESS=1)", path.display()));
    assert_eq!(text, want, "{name} differs from its golden file {}", path.display());
}
