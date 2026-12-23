//! **Lease-based operations need time sync** (docs/102 §8.7 rule 12, §10
//! "time sync unknown").
//!
//! A lease is a promise about time: where the machines' clocks are not known
//! to agree (`time-sync` not `yes` in the observed state), every live
//! operation that holds a lease is refused
//! (`serving/a-lease-without-time-sync`, from
//! `spec/serving-change.yaml` `fencing.needs-time-sync: [lease]`), and no
//! lease is taken. Serving continues: a write that holds no lease is
//! admitted as before.
//!
//! Mutation, measured: in `crates/pact-control/src/change/fence.rs`,
//! dropping the time-sync check of `admit` fails
//! `a_leased_write_is_refused_where_time_sync_is_unknown`; dropping the one
//! of `take` fails `no_lease_is_taken_where_time_sync_is_unknown`.

use pact_control::change::fence::{NO_TIME_SYNC, Write, admit, take};
use pact_control::observed::Observed;

fn observed(sync: Option<bool>) -> Observed {
    Observed {
        deployment: "observed".into(),
        time_sync: sync,
        ..Observed::default()
    }
}

fn leased() -> Write {
    Write {
        path: "pools.readers.settings.expert.placement".into(),
        writer: "revision".into(),
        leased: true,
        ..Write::default()
    }
}

#[test]
fn a_leased_write_is_refused_where_time_sync_is_unknown() {
    for sync in [None, Some(false)] {
        assert_eq!(admit(&leased(), &observed(sync)).unwrap_err().rule, NO_TIME_SYNC, "{sync:?}");
    }
    assert_eq!(admit(&leased(), &observed(Some(true))), Ok(()));
    let unleased = Write { leased: false, ..leased() };
    assert_eq!(admit(&unleased, &observed(None)), Ok(()), "serving continues");
}

#[test]
fn no_lease_is_taken_where_time_sync_is_unknown() {
    let units = vec!["u1".to_string()];
    assert_eq!(take(&units, "a", 100, &observed(None), 0).unwrap_err().rule, NO_TIME_SYNC);
    assert!(take(&units, "a", 100, &observed(Some(true)), 0).is_ok());
}
