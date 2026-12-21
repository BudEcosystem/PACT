//! **The data plane survives control-plane loss** (docs/102 §8.7 rule 9,
//! §10; acceptance 102-28).
//!
//! Mid-DAG, the control plane holding the fence goes away: a readers' unit
//! it was draining stays drained only while its lease lives. Once the lease
//! runs out the data plane carries on alone: the drained unit resumes
//! (`fencing.on-lease-expiry: {drained-units: resume}`), every unit keeps
//! its revision and its count, the gateway replicas keep the configuration
//! generation they acknowledged, and the splits keep their shares.
//!
//! The hole: a drained unit that waits for a control plane that is not
//! coming back takes its capacity out of serving for good.
//!
//! Mutation (docs/102 test 28: "let drained units stay drained without a
//! lease"), measured: in `crates/pact-control/src/change/fence.rs`,
//! `on_lease_expiry` leaving `drained` as it is fails
//! `a_drained_unit_resumes_when_its_lease_runs_out`; resuming whatever the
//! lease says fails `a_drained_unit_holds_while_its_lease_lives`.

#[path = "../../pact-control/tests/support/mod.rs"]
mod support;

use pact_control::change::fence::on_lease_expiry;
use pact_control::observed::{Fence, Lease, Observed};
use support::*;

fn mid_dag() -> Observed {
    let c = checked(&overlay("serving-observed", &[]));
    let (rd, lock) = compile(&c, "observed");
    let mut o = running(&rd, &lock, &[("gpu-80g", 8, 32)]);
    o.fence = Some(Fence {
        generation: 4,
        holder: "reconciler-a".into(),
        lease_until: 100,
    });
    o.generation_seen = Some(4);
    for u in &mut o.slice.units {
        if u.pool.as_deref() == Some("readers") {
            u.drained = true;
        }
    }
    o.leases = o
        .slice
        .units
        .iter()
        .map(|u| Lease {
            unit: u.unit.clone(),
            holder: "reconciler-a".into(),
            until: 100,
        })
        .collect();
    o.slice.gateway_replicas = vec![("gw-0".into(), Some(7)), ("gw-1".into(), Some(7))];
    o.slice.split_shares = vec![("observed".into(), 1.0)];
    o
}

#[test]
fn a_drained_unit_resumes_when_its_lease_runs_out() {
    let o = mid_dag();
    let after = on_lease_expiry(&o, 200);
    assert!(after.units.iter().all(|u| !u.drained), "{:#?}", after.units);
    for (was, now) in o.slice.units.iter().zip(&after.units) {
        assert_eq!((&was.unit, &was.revision, was.replicas, was.generation), (&now.unit, &now.revision, now.replicas, now.generation));
    }
    assert_eq!(after.gateway_replicas, o.slice.gateway_replicas, "gateways keep their generation");
    assert_eq!(after.split_shares, o.slice.split_shares, "splits keep their shares");
}

#[test]
fn a_drained_unit_holds_while_its_lease_lives() {
    let o = mid_dag();
    let after = on_lease_expiry(&o, 50);
    let readers = after.units.iter().find(|u| u.pool.as_deref() == Some("readers")).unwrap();
    assert!(readers.drained, "the lease still holds it");
}
