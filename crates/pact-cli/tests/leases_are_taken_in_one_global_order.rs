//! **Leases are taken in one global order** (docs/102 §8.7 rule 5, §10 "two
//! deployments race for capacity").
//!
//! An op takes the leases of the units it touches in unit-id order, all or
//! nothing. Two ops racing for overlapping units can then never each hold a
//! lease the other waits on: the first takes all of its own, the second
//! takes none and waits (`serving/a-lease-held-elsewhere`), and nothing is
//! left half-held.
//!
//! Mutations, measured (in `crates/pact-control/src/change/fence.rs`):
//! `lease_order` keeping the op's own order fails
//! `every_op_takes_its_leases_in_unit_id_order`; `take` keeping the leases
//! it took before the refused one (partial) fails
//! `an_op_that_cannot_take_every_lease_takes_none`.

use pact_control::change::fence::{LEASE_HELD, lease_order, take};
use pact_control::observed::Observed;

fn units(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

fn observed() -> Observed {
    Observed {
        deployment: "observed".into(),
        time_sync: Some(true),
        ..Observed::default()
    }
}

#[test]
fn every_op_takes_its_leases_in_unit_id_order() {
    assert_eq!(lease_order(&units(&["d#pool/b/unit", "d#pool/a/unit", "d#pool/b/unit"])), units(&["d#pool/a/unit", "d#pool/b/unit"]));
    let taken = take(&units(&["u3", "u1", "u2"]), "a", 100, &observed(), 0).unwrap();
    assert_eq!(taken.iter().map(|l| l.unit.as_str()).collect::<Vec<_>>(), ["u1", "u2", "u3"]);
}

#[test]
fn an_op_that_cannot_take_every_lease_takes_none() {
    let mut o = observed();
    // One deployment's op holds u1 and u2.
    o.leases = take(&units(&["u2", "u1"]), "deployment-a", 100, &o, 0).unwrap();
    // Another's needs u0 and u2: u0 is free, u2 is held, so it waits
    // holding nothing — not u0.
    let r = take(&units(&["u2", "u0"]), "deployment-b", 100, &o, 10).unwrap_err();
    assert_eq!(r.rule, LEASE_HELD);
    assert_eq!(r.path.as_deref(), Some("u2"));
    // Once deployment-a's leases run out, deployment-b takes both.
    let after = take(&units(&["u2", "u0"]), "deployment-b", 300, &o, 200).unwrap();
    assert_eq!(after.iter().map(|l| (l.unit.as_str(), l.holder.as_str())).collect::<Vec<_>>(), [("u0", "deployment-b"), ("u2", "deployment-b")]);
}
