//! **A second writer at run time is refused** (docs/102 §8.7 rules 1-3).
//!
//! Each field has one writer while it serves, named by
//! `spec/serving-change.yaml` `writers:`: the count lane writes the running
//! count, the tuner lane writes what `decided:` says is tuned, the engine
//! agent writes adapters it loads, and the revision writes everything else
//! (bounds among them). A write by anyone else — a target's own autoscaler,
//! a revision reaching for the running count — is refused
//! (`serving/two-writers-at-run-time`), and so is a target's own controller
//! left enabled beside PACT's lanes. Every write also carries the fence
//! generation: one below the fence's is refused
//! (`serving/a-write-under-an-older-generation`).
//!
//! Mutations, measured (in `crates/pact-control/src/change/fence.rs`):
//! dropping the writer check in `admit` fails
//! `a_write_by_anyone_but_the_fields_writer_is_refused`; `second_writers`
//! reporting nothing fails `a_target_controller_left_on_is_a_second_writer`;
//! dropping the generation check fails `a_write_under_an_older_generation_is_refused`.

use pact_control::change::fence::{OLDER_GENERATION, TWO_WRITERS, Write, admit, second_writers};
use pact_control::observed::{Fence, Observed};
use pact_loader::serving::resolved::CoWriterState;

fn observed() -> Observed {
    Observed {
        deployment: "observed".into(),
        time_sync: Some(true),
        ..Observed::default()
    }
}

fn write(path: &str, writer: &str) -> Write {
    Write {
        path: path.into(),
        writer: writer.into(),
        ..Write::default()
    }
}

#[test]
fn a_write_by_anyone_but_the_fields_writer_is_refused() {
    let o = observed();
    assert_eq!(admit(&write("replicas.pools.readers.count", "count-lane"), &o), Ok(()));
    for (path, who) in [("replicas.pools.readers.count", "autoscaler"), ("replicas.pools.readers.count", "revision"), ("replicas.pools.readers.at-most", "count-lane")] {
        let r = admit(&write(path, who), &o).unwrap_err();
        assert_eq!(r.rule, TWO_WRITERS, "{path} by {who}");
        assert_eq!(r.path.as_deref(), Some(path));
    }
    assert_eq!(admit(&write("replicas.pools.readers.at-most", "revision"), &o), Ok(()));
    let tuned = Write {
        how: Some("tuned".into()),
        ..write("pools.writers.settings.spec.drafts-per-round", "tuner-lane")
    };
    assert_eq!(admit(&tuned, &o), Ok(()));
    assert_eq!(admit(&write("pools.writers.settings.spec.drafts-per-round", "tuner-lane"), &o).unwrap_err().rule, TWO_WRITERS, "not tuned: the revision's");
}

#[test]
fn a_target_controller_left_on_is_a_second_writer() {
    let mut o = observed();
    o.slice.co_writers = vec![("autoscaler".into(), CoWriterState::Enabled), ("planner".into(), CoWriterState::Disabled)];
    let said = second_writers(&o);
    assert_eq!(said.iter().map(|r| (r.rule, r.path.as_deref())).collect::<Vec<_>>(), [(TWO_WRITERS, Some("autoscaler"))]);
}

#[test]
fn a_write_under_an_older_generation_is_refused() {
    let mut o = observed();
    o.fence = Some(Fence {
        generation: 5,
        holder: "reconciler-a".into(),
        lease_until: 100,
    });
    let at = |g: Option<u64>| Write {
        generation: g,
        ..write("replicas.pools.readers.count", "count-lane")
    };
    assert_eq!(admit(&at(Some(4)), &o).unwrap_err().rule, OLDER_GENERATION);
    assert_eq!(admit(&at(None), &o).unwrap_err().rule, OLDER_GENERATION, "a write under a fence carries its generation");
    assert_eq!(admit(&at(Some(5)), &o), Ok(()));
    assert_eq!(admit(&at(Some(6)), &o), Ok(()));
}
