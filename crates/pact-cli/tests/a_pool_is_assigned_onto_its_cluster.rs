//! **A pool is assigned onto its cluster** (plan §3.1 R, docs/102 §6.3
//! `assign`, §6.7): one assignment group per class a pool's members are
//! placed on, holding devices and machines per member, the keep-together
//! level held to the containment graph, the spread level, the share and
//! sharing, and the fit on that class with its terms; and, for a renderer,
//! what to ask the substrate for — the class's counts, its name on each
//! substrate, its platform, its processor facts, and the static launch
//! variables of the layout.
//!
//! Fixtures: `tests/trees/serving-resolved` (a processor-only class beside
//! an operator pool, a unit of two members across two machines) and
//! `examples/serving` (two machines kept together in a rack; a quarter of a
//! device).
//!
//! Mutations, measured (each in a copy of the tree, restored after; in
//! `crates/pact-loader/src/serving/resolved/assign.rs` unless named):
//! - `devices_per_member` as machines × the most devices on one machine
//!   (`fit::unit_size`) instead of `fit::unit_devices` (a unit of members
//!   counted as 2 × 4): `a_unit_of_members_is_assigned_the_sum_of_its_devices`
//!   fails;
//! - the keep-together level kept without asking `fit::holds_machines`:
//!   `a_level_that_holds_no_machines_keeps_nothing_together` fails;
//! - `classes` taking the first listed class whatever its fit:
//!   `first_that_fits_takes_the_first_class_that_holds_the_unit` fails;
//! - `statics` writing `world-size` as `devices-per-node`:
//!   `a_renderer_is_told_what_to_ask_the_substrate_for` fails;
//! - an assignment group's `placement` left at its default
//!   (`resolved/assign.rs`, `fn assign`):
//!   `a_renderer_is_told_what_to_ask_the_substrate_for` fails;
//! - `hardware::Unit::on_host` ignoring a class's host memory
//!   (`crates/pact-loader/src/hardware.rs`):
//!   `a_processor_class_fits_by_its_host_memory` fails.

mod serving_support;

use serde_json::Value;
use serving_support::*;

fn pool<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no pool {name}"))
}

fn groups(v: &Value, name: &str) -> Vec<Value> {
    pool(v, name)["assignment"].as_array().unwrap().clone()
}

fn compiled(path: impl AsRef<std::path::Path>) -> Value {
    let r = compile(path);
    assert!(r.ok(), "{}", r.stderr);
    r.json()
}

fn loaded(root: &str) -> pact_loader::serving::Checked {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    pact_loader::serving::checked(camino::Utf8Path::new(root), &schema, &models)
}

fn merged(c: &pact_loader::serving::Checked, name: &str) -> pact_loader::serving::Merged {
    pact_loader::serving::resolve::merged(&c.catalogue())
        .into_iter()
        .find(|m| !m.is_fixture && m.name == name)
        .unwrap()
}

#[test]
fn a_unit_of_members_is_assigned_the_sum_of_its_devices() {
    let v = compiled(tree("serving-resolved").join("deployments/chat-members"));
    let g = groups(&v, "split");
    assert_eq!(g.len(), 1, "first-that-fits: one class");
    assert_eq!(g[0]["id"], "chat-members#pool/split/assign/gpu-a");
    assert_eq!(g[0]["level"], "R");
    assert_eq!(g[0]["class"], "gpu-a");
    assert_eq!(g[0]["devices-per-member"], 6, "2 for attention and 4 for the feed-forward layers");
    assert_eq!(g[0]["machines-per-member"], 2, "one machine each");
    assert_eq!(g[0]["keep-together"], "rack", "a rack holds machines");
    assert_eq!(g[0]["keep-together-mode"], "pack", "pack when the mode is not written");
    assert_eq!(g[0]["members-at-least"], 1);
}

#[test]
fn two_machines_are_kept_together_where_the_cluster_holds_them() {
    let v = compiled(example().join("deployments/chat-pp2"));
    let g = &groups(&v, "stages")[0];
    assert_eq!(g["class"], "gpu-48g");
    assert_eq!((g["machines-per-member"].as_u64(), g["devices-per-member"].as_u64()), (Some(2), Some(8)));
    assert_eq!(g["keep-together"], "rack");
    let shared = compiled(example().join("deployments/decide"));
    let g = &groups(&shared, "answerers")[0];
    assert_eq!(g["share"], 0.25, "a quarter of one device");
    assert_eq!(g["sharing"], "fraction");
}

#[test]
fn a_level_that_holds_no_machines_keeps_nothing_together() {
    // One machine per member: `node` is a level of the cluster and holds the
    // member whole, so it is kept.
    let one = edited(
        "serving-resolved",
        "deployments/chat-mixed/deployment.yaml",
        "spread-over: rack",
        "spread-over: rack\n      keep-together: {level: node, mode: exclusive}",
    );
    let v = compiled(format!("{one}/deployments/chat-mixed"));
    for g in groups(&v, "mixed") {
        assert_eq!(g["keep-together"], "node");
        assert_eq!(g["keep-together-mode"], "exclusive");
        assert_eq!(g["spread-over"], "rack");
    }
    // A member across two machines cannot be kept together on one: the
    // checker refuses it, and nothing is assigned that way.
    let two = edited(
        "serving-resolved",
        "deployments/chat-members/deployment.yaml",
        "keep-together: {level: rack}",
        "keep-together: {level: node}",
    );
    let out = check(&two);
    assert_refused(&out, "serving/a-unit-across-nodes-with-nothing-keeping-it-together");
    let c = loaded(&two);
    let m = merged(&c, "chat-members");
    let g = pact_loader::serving::resolved::assign::assign(&c.catalogue(), &m, "split");
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].keep_together, None, "one 'node' does not hold two machines");
}

#[test]
fn first_that_fits_takes_the_first_class_that_holds_the_unit() {
    let first = edited(
        "serving-resolved",
        "deployments/chat-mixed/deployment.yaml",
        "alternatives: mix",
        "alternatives: first-that-fits",
    );
    let v = compiled(format!("{first}/deployments/chat-mixed"));
    let g = groups(&v, "mixed");
    assert_eq!(g.len(), 1);
    assert_eq!(g[0]["class"], "gpu-a", "the first listed, which fits");
    assert_eq!(g[0]["members-at-least"], 5, "all of them on the one class");
    // The first class too small: the second is used, and the key follows it.
    let small = edited_all(
        "serving-resolved",
        &[
            ("deployments/chat-mixed/deployment.yaml", "alternatives: mix", "alternatives: first-that-fits"),
            ("clusters/site-r/cluster.yaml", "memory: 80 GB", "memory: 8 GB"),
        ],
    );
    let v = compiled(format!("{small}/deployments/chat-mixed"));
    let g = groups(&v, "mixed");
    assert_eq!(g.len(), 1);
    assert_eq!(g[0]["class"], "gpu-b", "16 GB of weights do not fit in 8 GB");
    assert_eq!(g[0]["fit"]["verdict"], "fits");
    let key = &pool(&v, "mixed")["engine"]["key"];
    assert_eq!(key["device-class"], "gpu-b");
    assert_eq!(key["platform"]["name"], "other-runtime");
}

#[test]
fn the_fit_is_decided_on_each_class_with_its_terms() {
    let small = edited(
        "serving-resolved",
        "clusters/site-r/cluster.yaml",
        "memory: 48 GB",
        "memory: 16 GB",
    );
    // A mixed pool runs on both at once: the small class is over, and the
    // checker refuses the deployment; the groups still say which class it is.
    let out = check(&small);
    assert_refused(&out, "loader/a-unit-that-cannot-hold-its-model");
    let c = loaded(&small);
    let m = merged(&c, "chat-mixed");
    let g = pact_loader::serving::resolved::assign::assign(&c.catalogue(), &m, "mixed");
    let verdicts: Vec<(&str, &str)> = g.iter().map(|g| (g.class.as_str(), g.fit.verdict.as_str())).collect();
    assert_eq!(verdicts, [("gpu-a", "fits"), ("gpu-b", "over")]);
    let terms: Vec<&str> = g[0].fit.terms.iter().map(|t| t.what.as_str()).collect();
    assert!(terms.iter().any(|t| t.contains("weights of 'chat-model-a'")), "{terms:?}");
    assert!(g[0].fit.terms.iter().all(|t| t.bytes.is_some()), "every term written");
}

#[test]
fn a_processor_class_fits_by_its_host_memory() {
    let v = compiled(tree("serving-resolved").join("deployments/chat-cpu"));
    let g = &groups(&v, "on-processors")[0];
    assert_eq!(g["class"], "cpu-x");
    assert_eq!(g["fit"]["verdict"], "fits");
    assert_eq!(g["members-at-least"], 2);
    // On a processor class every term is held in the machine's memory: too
    // little of it, and the unit is over there.
    let small = edited("serving-resolved", "clusters/site-r/cluster.yaml", "host-memory: 512 GB\n    cores", "host-memory: 8 GB\n    cores");
    assert_refused(&check(&small), "loader/a-unit-that-cannot-hold-its-model");
    let c = loaded(&small);
    let m = merged(&c, "chat-cpu");
    let g = pact_loader::serving::resolved::assign::assign(&c.catalogue(), &m, "on-processors");
    assert_eq!(g[0].fit.verdict, "over", "25 GB of terms in 8 GB of host memory");
    // An operator is a pool like any other: assigned, keyed and resolved.
    let voters = pool(&v, "voters");
    assert_eq!(voters["assignment"][0]["class"], "gpu-a");
    let kinds: Vec<&str> = voters["engine"]["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["section"] == "work-kinds")
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["combine"]);
}

#[test]
fn a_renderer_is_told_what_to_ask_the_substrate_for() {
    let root = tree("serving-resolved");
    let c = loaded(root.to_str().unwrap());
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let cat = c.catalogue();
    let cpu = merged(&c, "chat-cpu");
    let p = pact_loader::serving::resolved::assign::placement(&cat, &cpu, "on-processors", "cpu-x").unwrap();
    assert_eq!(p.kind.as_deref(), Some("cpu"));
    assert_eq!((p.cores, p.sockets, p.numa_nodes), (Some(64), Some(2), Some(2)));
    assert_eq!(p.instructions, ["vector-512", "matrix-tiles"]);
    assert!(p.requested_as.is_empty(), "nothing to ask a substrate for beyond the machine");
    let mixed = merged(&c, "chat-mixed");
    let p = pact_loader::serving::resolved::assign::placement(&cat, &mixed, "mixed", "gpu-b").unwrap();
    assert_eq!(p.requested_as.get("kubernetes").map(String::as_str), Some("example.org/accelerator"));
    assert_eq!(p.platform.as_ref().map(|p| (p.name.as_str(), p.version.as_deref())), Some(("other-runtime", Some("3.1"))));
    assert_eq!((p.per_node, p.scale_up), (Some(4), Some(4)));

    let ex = loaded(example().to_str().unwrap());
    let pp2 = merged(&ex, "chat-pp2");
    let p = pact_loader::serving::resolved::assign::placement(&ex.catalogue(), &pp2, "stages", "gpu-48g").unwrap();
    let s: Vec<(&str, u64)> = p.statics.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(
        s,
        [("devices-per-node", 4), ("dp-local", 1), ("dp-size", 1), ("nodes", 2), ("world-size", 8)],
        "two machines of four devices, written as literals"
    );

    // `pact compile` prints it on each assignment group.
    let r = compile(root.join("deployments/chat-cpu"));
    assert!(r.ok(), "{}", r.stderr);
    let v = r.json();
    let pool = v["pools"].as_array().unwrap().iter().find(|p| p["name"] == "on-processors").unwrap();
    let placement = &pool["assignment"][0]["placement"];
    assert_eq!(placement["kind"], "cpu", "{placement}");
    assert_eq!((placement["cores"].as_i64(), placement["sockets"].as_i64(), placement["numa-nodes"].as_i64()), (Some(64), Some(2), Some(2)));
    assert_eq!(placement["statics"]["world-size"], 1, "{placement}");
}
