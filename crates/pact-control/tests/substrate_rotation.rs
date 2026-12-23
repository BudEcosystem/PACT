//! **Rotation before walltime** (docs/102 §6.7 "rotate before walltime",
//! §8.7 rule 10, §10 "Slurm walltime"): each job of a unit on a substrate
//! whose record states a `max-walltime` is replaced before then, at its own
//! revision, with the old and the new serving together for `rotate-before`;
//! with no capacity for the overlap the reservation is the `on-stall`
//! trigger.
//!
//! On the batch fixture (`tests/trees/serving-batch`, two one-machine jobs on
//! site B) and the worked catalogue's records.
//!
//! Mutations, measured (each made in `substrate/rotation.rs`, seen to fail
//! the test named, and undone):
//! - replace-at computed without `rotate-before` (at the walltime itself):
//!   `a_job_is_replaced_before_its_walltime_through_five_ops`;
//! - the ops not chained (`after` empty):
//!   `a_job_is_replaced_before_its_walltime_through_five_ops`;
//! - the replacement named without the rotation count:
//!   `a_job_is_replaced_before_its_walltime_through_five_ops`;
//! - capacity never taken off as rotations reserve it:
//!   `no_capacity_for_the_overlap_is_the_on_stall_trigger`;
//! - `max-walltime` read from the `walltime` limit (the scheduler's spelling,
//!   which `pact` does not read): `a_job_is_replaced_before_its_walltime_through_five_ops`;
//! - `stalls` never true: `no_capacity_for_the_overlap_is_the_on_stall_trigger`.

mod support;

use std::time::Duration;

use pact_control::change::OpKind;
use pact_control::observed::Capacity;
use pact_control::substrate::rotation::{Job, ON_STALL, rotate_jobs, stalls};
use pact_render::TargetRecord;
use support::*;

fn record(c: &pact_loader::serving::Checked, name: &str) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", name).unwrap()
}

fn batch() -> pact_loader::serving::Checked {
    let c = checked(&overlay("serving-batch", &[]));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    c
}

fn job(lock: &pact_loader::serving::lock::Lock, started_at: u64) -> Job {
    Job {
        unit: "batch-chat#pool/together/unit".into(),
        pool: Some("together".into()),
        revision: lock.short(),
        started_at,
        rotations: 0,
        replicas: 2,
    }
}

#[test]
fn a_job_is_replaced_before_its_walltime_through_five_ops() {
    let c = batch();
    let (rd, lock) = compile(&c, "batch-chat");
    let observed = running(&rd, &lock, &[("gpu-48g", 4, 12)]);
    let rotations = rotate_jobs(&rd, &record(&c, "slurm"), &observed, &[job(&lock, 1_000)]);
    assert_eq!(rotations.len(), 1, "{rotations:#?}");
    let r = &rotations[0];
    assert_eq!(r.revision, lock.short());
    assert_eq!(r.replace_at, 1_000 + 7 * 86_400 - 3_600, "seven days of walltime, one hour before");
    assert_eq!(r.overlap, Duration::from_secs(3_600));
    let kinds: Vec<OpKind> = r.ops.iter().map(|o| o.op).collect();
    assert_eq!(kinds, [OpKind::Reserve, OpKind::Rotate, OpKind::Verify, OpKind::ShiftSplit, OpKind::Retire]);
    for (i, o) in r.ops.iter().enumerate() {
        assert_eq!(o.id, format!("o{}", i + 1));
        assert_eq!(o.after, if i == 0 { Vec::<String>::new() } else { vec![format!("o{i}")] }, "{o:#?}");
        assert_eq!(o.revision, lock.short(), "every op at the unit's own revision");
    }
    assert!(!stalls(r));
    assert_eq!(
        r.ops[1].objects,
        [
            "slurm/batch-script/batch-chat-together-0-r1",
            "slurm/batch-script/batch-chat-together-1-r1",
            "slurm/rank-script/batch-chat-together-0-r1",
            "slurm/rank-script/batch-chat-together-1-r1",
        ]
    );
    assert_eq!(r.ops[3].objects, ["slurm/endpoints-file/batch-chat-endpoints"], "the shift rewrites the endpoints file");
    assert_eq!(r.ops[4].objects[0], "slurm/batch-script/batch-chat-together-0", "the old jobs retire");
    assert_eq!(r.ops[4].drain_within.as_deref(), Some("3600s"));
    assert!(r.ops[2].checks.iter().any(|c| c.contains("\"engine\":\"token-engine-a\"")), "{:#?}", r.ops[2].checks);

    // Rotated once already: the next is named r2, and the old one r1.
    let mut again = job(&lock, 1_000);
    again.rotations = 1;
    let r = &rotate_jobs(&rd, &record(&c, "slurm"), &observed, &[again])[0];
    assert!(r.ops[1].objects[0].ends_with("-r2") && r.ops[4].objects[0].ends_with("-r1"), "{:#?}", r.ops);
}

#[test]
fn no_capacity_for_the_overlap_is_the_on_stall_trigger() {
    let c = batch();
    let (rd, lock) = compile(&c, "batch-chat");
    let slurm = record(&c, "slurm");
    let mut observed = running(&rd, &lock, &[("gpu-48g", 0, 12)]);
    let r = &rotate_jobs(&rd, &slurm, &observed, &[job(&lock, 0)])[0];
    assert!(stalls(r), "{:#?}", r.ops[0]);
    let check = r.ops[0].checks.iter().find(|c| c.starts_with(ON_STALL)).unwrap();
    assert!(check.contains("2 'gpu-48g' device(s) wanted") && check.contains("0 free") && check.contains(&(7 * 86_400).to_string()), "{check}");

    // Two jobs falling due, room for one overlap: the first to fall due
    // takes it, the second waits.
    observed.capacity.insert("gpu-48g".into(), Capacity { free: 2, total: 12 });
    let mut later = job(&lock, 50);
    later.unit = "batch-chat#pool/other/unit".into();
    let both = rotate_jobs(&rd, &slurm, &observed, &[later, job(&lock, 0)]);
    assert_eq!(both.iter().map(|r| (r.replace_at, stalls(r))).collect::<Vec<_>>(), [(7 * 86_400 - 3_600, false), (7 * 86_400 - 3_550, true)]);

    // Capacity not observed at all: unknown, so it waits too.
    observed.capacity.clear();
    assert!(stalls(&rotate_jobs(&rd, &slurm, &observed, &[job(&lock, 0)])[0]));
}

#[test]
fn a_target_with_no_walltime_rotates_nothing() {
    let c = batch();
    let (rd, lock) = compile(&c, "batch-chat");
    let observed = running(&rd, &lock, &[("gpu-48g", 4, 12)]);
    assert!(rotate_jobs(&rd, &record(&c, "bare-metal"), &observed, &[job(&lock, 0)]).is_empty());
    let mut slurm = record(&c, "slurm");
    slurm.limits.remove("max-walltime");
    assert!(slurm.limits.contains_key("walltime"));
    assert!(rotate_jobs(&rd, &slurm, &observed, &[job(&lock, 0)]).is_empty(), "the scheduler's own spelling is not read as a length");
}

/// `D-HH:MM:SS`, as the scheduler reads `--time` (sbatch's manual).
fn scheduler_time(text: &str) -> u64 {
    let (days, rest) = text.split_once('-').unwrap_or(("0", text));
    let hms: Vec<u64> = rest.split(':').map(|x| x.parse().unwrap()).collect();
    days.parse::<u64>().unwrap() * 86_400 + hms[0] * 3_600 + hms[1] * 60 + hms[2]
}

#[test]
fn the_walltime_the_scheduler_is_given_is_the_one_rotations_are_scheduled_by() {
    let slurm = record(&example(), "slurm");
    let given = slurm.limit("walltime").and_then(|l| l.value.clone()).unwrap();
    let read = slurm.limit("max-walltime").and_then(|l| l.value.clone()).unwrap();
    assert_eq!(Some(Duration::from_secs(scheduler_time(&given))), pact_control::duration(&read));
    let before = pact_control::duration(slurm.limit("rotate-before").and_then(|l| l.value.as_deref()).unwrap()).unwrap();
    assert!(before < Duration::from_secs(scheduler_time(&given)), "the overlap starts inside the job's life");
}

/// The observed state says when each unit's allocation started
/// (`units[].started-at`) and how often it was rotated (`units[].rotations`);
/// `substrate::rotate` reads both from it, so a unit's rotation comes from
/// what was observed, not from a job given by hand. A unit that says no start
/// is not rotated: its walltime cannot be counted from anything.
///
/// Mutation, measured: `observed.rs` not copying `started_at` into the unit
/// (or `slice_json` not printing it) leaves `substrate::rotate` with no job and
/// fails the first assertion; dropping `rotations` names the replacement
/// `-r1` and fails the second.
#[test]
fn the_observed_start_of_a_unit_is_what_it_is_rotated_by() {
    let c = batch();
    let (rd, lock) = compile(&c, "batch-chat");
    let slurm = record(&c, "slurm");
    let mut observed = running(&rd, &lock, &[("gpu-48g", 4, 12)]);
    assert!(pact_control::substrate::rotate(&rd, &slurm, &observed).is_empty(), "no start observed, no rotation");
    let u = observed.slice.units.iter_mut().find(|u| u.unit == "batch-chat#pool/together/unit").expect("the together unit");
    u.replicas = Some(2);
    u.started_at = Some(1_000);
    u.rotations = Some(1);
    let text = pact_control::observed::to_json(&observed).to_string();
    let read = pact_control::observed::read(&text, "observed.json").unwrap_or_else(|d| panic!("{d:?}"));
    let mut given = job(&lock, 1_000);
    given.rotations = 1;
    let rotated = pact_control::substrate::rotate(&rd, &slurm, &read);
    assert_eq!(rotated, rotate_jobs(&rd, &slurm, &read, &[given]));
    assert!(rotated[0].ops[1].objects[0].ends_with("-r2"), "{:#?}", rotated[0].ops);
}
