//! **What KServe services say is read back** (plan §5.7): `observe` over
//! the services a render wrote gives every unit of the deployment — the main
//! workload's and the `prefill` section's — labelled with the locked
//! revision, with the replicas written; and the record's `autoscaler`
//! co-writer `disabled`, since no `scaling` section is written. A service
//! whose `scaling` section someone has added is read back with the
//! autoscaler `enabled`.
//!
//! The hole: a rollout that cannot see a unit's revision never knows it has
//! arrived, and an autoscaler someone turned on beside `pact` would write the
//! counts unseen.
//!
//! Mutations, measured (in `crates/pact-render/src/targets/kserve.rs`
//! `observe`):
//! - the loop over `[&MAIN, &PREFILL]` cut to `MAIN`:
//!   `every_unit_is_read_back_at_the_locked_revision` fails;
//! - `scaled` never set: `an_autoscaler_turned_on_is_read_back_enabled`
//!   fails;
//! - the state written `Disabled` whatever `scaled` says: the same test fails.

mod support;

use pact_loader::serving::Checked;
use pact_render::names::{UNIT, pod_labels};
use pact_render::{Body, CoWriterState, TargetRecord};
use serde_json::json;
use support::*;

fn kserve(c: &Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "kserve").unwrap()
}

#[test]
fn every_unit_is_read_back_at_the_locked_revision() {
    let c = example();
    for d in ["chat-a", "chat-b-pd"] {
        let (rd, lock) = compile(&c, d);
        let r = pact_render::renderer("kserve").unwrap();
        let set = render(&rd, &lock, &[request("kserve", r, kserve(&c), None)], &every_piece());
        assert!(!set.refused(), "{d}: {:#?}", set.targets[0].refusals);
        let o = r.observe(&set.targets[0].objects, &kserve(&c));
        assert_eq!(o.units.len(), rd.pools.len(), "{d}");
        for pool in &rd.pools {
            let unit = pod_labels(&rd, &lock, &pool.name, &[]).into_iter().find(|(k, _)| k == UNIT).unwrap().1;
            let u = o.units.iter().find(|u| u.unit == unit).unwrap_or_else(|| panic!("{d}: '{}' read back", pool.name));
            assert_eq!(u.revision.as_deref(), Some(lock.short().as_str()), "{d}");
            assert_eq!(u.replicas, Some(1), "{d}");
        }
        assert_eq!(o.co_writers, [("autoscaler".to_string(), CoWriterState::Disabled)], "{d}");
    }
    let (rd, lock) = compile(&c, "chat-b-pd");
    let r = pact_render::renderer("kserve").unwrap();
    let set = render(&rd, &lock, &[request("kserve", r, kserve(&c), None)], &every_piece());
    let roles: Vec<String> = r.observe(&set.targets[0].objects, &kserve(&c)).units.iter().filter_map(|u| u.role.clone()).collect();
    let mut roles = roles;
    roles.sort();
    assert_eq!(roles, ["main", "prefill"]);
}

#[test]
fn an_autoscaler_turned_on_is_read_back_enabled() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-b-pd");
    let r = pact_render::renderer("kserve").unwrap();
    let set = render(&rd, &lock, &[request("kserve", r, kserve(&c), None)], &every_piece());
    for at in [&["spec"][..], &["spec", "prefill"][..]] {
        let mut objects = set.targets[0].objects.clone();
        if let Body::Manifest(v) = &mut objects[0].body {
            let mut here = v;
            for k in at {
                here = &mut here[*k];
            }
            here["scaling"] = json!({"minReplicas": 1, "maxReplicas": 4});
        }
        let o = r.observe(&objects, &kserve(&c));
        assert_eq!(o.co_writers, [("autoscaler".to_string(), CoWriterState::Enabled)], "{at:?}");
    }
}
