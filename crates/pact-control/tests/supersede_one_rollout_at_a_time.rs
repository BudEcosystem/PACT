//! `supersede::standing` (docs/102 §8.5, §8.7 rules 4 and 6): whether a new
//! plan may go ahead over what is in flight, on observed states written by
//! hand.
//!
//! - nothing in flight: it goes;
//! - its own revision in flight: it resumes;
//! - a lower priority in flight: it pre-empts;
//! - a higher priority in flight: it waits;
//! - the same priority: per the in-flight revision's stored
//!   `when-superseded` — `at-next-op` supersedes (naming the op it waits
//!   for), `after-finish` waits.
//!
//! Mutation, measured: ignoring the stored `when-superseded` (always
//! `at-next-op`) fails `the_same_priority_follows_when_superseded`; reading
//! the in-flight priority as ours fails `a_priority_decides_who_goes`.

use std::collections::BTreeSet;

use pact_control::change::Priority;
use pact_control::change::supersede::standing;
use pact_control::observed::{InFlight, Observed, StoredRevision};

fn in_flight(revision: &str, priority: &str) -> Observed {
    Observed {
        in_flight: Some(InFlight {
            revision: revision.into(),
            current: Some("o3".into()),
            priority: priority.into(),
            ..InFlight::default()
        }),
        ..Observed::default()
    }
}

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

#[test]
fn nothing_in_flight_or_its_own_revision() {
    assert_eq!(standing("r2", &none(), Priority::Rollout, &Observed::default()), Default::default());
    let s = standing("r2", &none(), Priority::Rollout, &in_flight("r2", "rollout"));
    assert_eq!(s.held, None);
    assert_eq!(s.flags, vec!["resumes:r2".to_string()]);
}

#[test]
fn a_priority_decides_who_goes() {
    let s = standing("r3", &none(), Priority::Rollback, &in_flight("r2", "rollout"));
    assert_eq!((s.held, s.flags), (None, vec!["pre-empts:r2".to_string()]));
    let s = standing("r3", &none(), Priority::Rollout, &in_flight("r2", "fault"));
    assert!(s.held.is_some_and(|w| w.contains("fault")));
    let s = standing("r3", &none(), Priority::Scaling, &in_flight("r2", "rollout"));
    assert!(s.held.is_some());
}

#[test]
fn the_same_priority_follows_when_superseded() {
    let s = standing("r3", &none(), Priority::Rollout, &in_flight("r2", "rollout"));
    assert_eq!((s.held, s.flags), (None, vec!["supersedes:r2 after its op o3".to_string()]));
    let mut o = in_flight("r2", "rollout");
    o.running = vec![StoredRevision {
        short: "r2".into(),
        compiled: serde_json::json!({"fields": [{"path": "revision.when-superseded", "value": "after-finish"}]}),
        ..StoredRevision::default()
    }];
    let s = standing("r3", &none(), Priority::Rollout, &o);
    assert!(s.held.is_some_and(|w| w.contains("after-finish")));
}
