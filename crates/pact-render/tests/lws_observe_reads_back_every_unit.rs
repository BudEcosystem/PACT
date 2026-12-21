//! **What LWS objects say is read back** (plan §5.7): `observe` over the
//! objects a render wrote gives every unit of the deployment, labelled with
//! the locked revision, once per template of its group (the leader's and the
//! workers'), with the group count written; LWS has no co-writer, so none is
//! reported.
//!
//! The hole: an observer that reads the wrong template, or no revision, would
//! report a running revision as unknown, and a rollout would never see its
//! units arrive.
//!
//! Mutations, measured (in `crates/pact-render/src/targets/lws.rs`
//! `observe`):
//! - the revision read as `None`: `every_unit_is_read_back_at_the_locked_revision`
//!   fails;
//! - the loop over `[leader-template, worker-template]` cut to the worker
//!   template: `a_group_of_two_pods_is_read_back_as_its_leader_and_its_workers`
//!   fails;
//! - `replicas` read from `group-size`:
//!   `a_group_of_two_pods_is_read_back_as_its_leader_and_its_workers` fails
//!   (size 2, one replica).

mod support;

use pact_loader::serving::Checked;
use pact_render::TargetRecord;
use pact_render::names::{UNIT, pod_labels};
use support::*;

fn lws(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "lws").unwrap()
}

/// `examples/serving` with requests R-S5-1 and R-S5-2 applied (as in
/// `lws_renders_a_unit_as_one_group.rs`).
fn pp2_tree() -> Checked {
    let dir = fresh("lws-observe");
    copy_tree(&repo().join("examples/serving"), &dir);
    let engine = dir.join("engines/token-engine-a.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    if !text.contains("port:coordination") {
        let text = text.replace("\"var:leader-port\"", "\"port:coordination\"").replace(
            "  metrics: {number: 9400, serves: [metrics]}\n",
            "  metrics: {number: 9400, serves: [metrics]}\n  coordination: {number: 29500, serves: [control]}\n",
        );
        std::fs::write(&engine, text).unwrap();
    }
    let cluster = dir.join("clusters/site-b/cluster.yaml");
    let text = std::fs::read_to_string(&cluster).unwrap();
    if !text.lines().any(|l| l.starts_with("profile:")) {
        std::fs::write(&cluster, format!("{text}profile: site\n")).unwrap();
    }
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

/// Render `d` on LWS and read its objects back.
fn round_trip(c: &Checked, d: &str) -> (pact_render::ObservedSlice, pact_render::ResolvedDeployment, pact_render::Lock) {
    let (rd, lock) = compile(c, d);
    let r = pact_render::renderer("lws").unwrap();
    let set = render(&rd, &lock, &[request("lws", r, lws(c), None)], &every_piece());
    assert!(!set.refused(), "{:#?}", set.targets[0].refusals);
    let o = r.observe(&set.targets[0].objects, &lws(c));
    (o, rd, lock)
}

#[test]
fn every_unit_is_read_back_at_the_locked_revision() {
    let c = example();
    for d in ["chat-a", "chat-b-pd"] {
        let (o, rd, lock) = round_trip(&c, d);
        assert_eq!(o.units.len(), rd.pools.len(), "{d}: one template per one-pod unit");
        for pool in &rd.pools {
            let unit = pod_labels(&rd, &lock, &pool.name, &[]).into_iter().find(|(k, _)| k == UNIT).unwrap().1;
            let u = o.units.iter().find(|u| u.unit == unit).unwrap_or_else(|| panic!("{d}: unit of '{}' read back", pool.name));
            assert_eq!(u.revision.as_deref(), Some(lock.short().as_str()), "{d}");
            assert_eq!(u.replicas, Some(1), "{d}");
            assert_eq!(u.role.as_deref(), Some("worker"));
        }
        assert!(o.co_writers.is_empty(), "LWS has no co-writer");
    }
}

#[test]
fn a_group_of_two_pods_is_read_back_as_its_leader_and_its_workers() {
    let c = pp2_tree();
    let (o, _, lock) = round_trip(&c, "chat-pp2");
    let roles: Vec<&str> = o.units.iter().filter_map(|u| u.role.as_deref()).collect();
    assert_eq!(roles, ["leader", "worker"]);
    assert!(o.units.iter().all(|u| u.revision.as_deref() == Some(lock.short().as_str()) && u.replicas == Some(1)), "{:#?}", o.units);
    assert_eq!(o.units[0].unit, o.units[1].unit, "one unit");
}
