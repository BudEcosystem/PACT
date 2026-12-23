//! **The batch-scheduler target in phase 3b** (docs/102 §6.7, §8.7 rule 3,
//! §14 row 3b): the fence generation in every header and in the endpoints
//! file when the planner set one, the endpoints file in the picker's file
//! format, `observe` reading generation and drain back from the headers,
//! and the replacement job of a rotation as the same render under a new
//! job name.
//!
//! The endpoints file's format is the picker's file discovery (read from
//! llm-d-inference-scheduler docs/discovery.md:365-380: a top-level
//! `endpoints:` list whose entries have `name`, `address`, `port` as a
//! string, and `labels`).
//!
//! Mutations, measured (each made in `targets/slurm.rs` or
//! `targets/bare_metal.rs`, seen to fail the test named, and undone):
//! - the generation left out of `header`:
//!   `the_generation_is_in_every_header_and_the_endpoints_file_only_when_set`;
//! - `observe_text` keyed by unit alone (one entry for two revisions):
//!   `observe_reads_the_generation_and_a_drain_back_from_the_headers`;
//! - `pact/drained` ignored by `observe_text`:
//!   `observe_reads_the_generation_and_a_drain_back_from_the_headers`;
//! - `rotated` writing no rotation suffix, or keeping the `--nodelist` pin:
//!   `a_replacement_job_is_the_same_render_under_a_new_job_name`;
//! - the endpoints port written as a number:
//!   `the_endpoints_file_is_the_pickers_file_format`.

mod support;

use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::targets::slurm::rotated;
use pact_render::{Body, Mode, Object, Piece, RenderSet, Renderer, Request, TargetRecord};
use support::*;

fn slurm() -> &'static dyn Renderer {
    pact_render::renderer("slurm").expect("the slurm renderer is built in")
}

fn record_of(c: &pact_loader::serving::Checked) -> TargetRecord {
    TargetRecord::from_catalogue(&c.catalogue(), "render-targets", "slurm").unwrap()
}

fn profile_of(rd: &ResolvedDeployment) -> Vec<Piece> {
    rd.cluster.profile.as_ref().map(|p| p.runs.iter().filter_map(|w| Piece::from_word(w)).collect()).unwrap_or_default()
}

fn run(rd: &ResolvedDeployment, lock: &Lock, record: TargetRecord) -> RenderSet {
    let req = Request {
        target: "slurm".to_string(),
        renderer: slurm(),
        record,
        substrate: None,
        mode: Some(Mode::Native),
    };
    let set = render(rd, lock, &[req], &profile_of(rd));
    assert!(!set.refused(), "{:#?}", set.targets[0].refusals);
    set
}

fn text(o: &Object) -> String {
    match &o.body {
        Body::Text { text, .. } => text.clone(),
        Body::Manifest(v) => pact_render::yaml::emit(v),
    }
}

#[test]
fn the_generation_is_in_every_header_and_the_endpoints_file_only_when_set() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-pp2");
    let plain = run(&rd, &lock, record_of(&c));
    for o in &plain.targets[0].objects {
        assert!(!text(o).contains("pact/generation"), "{}: written with no generation set", o.file);
    }
    rd.revision.generation = Some(7);
    let set = run(&rd, &lock, record_of(&c));
    for o in &set.targets[0].objects {
        let body = text(o);
        let wanted = if o.kind == "endpoints-file" { "\"pact/generation\": \"7\"" } else { "# pact/generation: 7" };
        assert!(body.lines().any(|l| l.trim() == wanted), "{} lacks {wanted}:\n{body}", o.file);
    }
}

#[test]
fn the_endpoints_file_is_the_pickers_file_format() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    let o = set.targets[0].objects.iter().find(|o| o.kind == "endpoints-file").expect("an endpoints file");
    let Body::Manifest(v) = &o.body else { panic!("a structured file") };
    let entries = v["endpoints"].as_array().expect("a top-level `endpoints:` list");
    assert_eq!(entries.len(), 1, "one endpoint per replica that answers: {v:#}");
    let e = &entries[0];
    assert_eq!(e["name"], "chat-pp2-stages");
    assert_eq!(e["address"], "10.0.1.11");
    assert_eq!(e["port"], serde_json::json!("8000"), "the port is a string in the picker's format");
    assert_eq!(e["labels"]["pact/revision"], serde_json::json!(lock.short()));
    assert_eq!(e.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), ["name", "address", "port", "labels"], "in the order the format writes them");
}

#[test]
fn observe_reads_the_generation_and_a_drain_back_from_the_headers() {
    let c = example();
    let (mut rd, lock) = compile(&c, "chat-pp2");
    rd.revision.generation = Some(3);
    let mut objects = run(&rd, &lock, record_of(&c)).targets[0].objects.clone();
    let o = slurm().observe(&objects, &record_of(&c));
    assert_eq!(o.units.len(), 1);
    let u = &o.units[0];
    assert_eq!((u.generation, u.drained, u.pool.as_deref()), (Some(3), false, Some("stages")));

    // The driver marks the job drained in its header.
    for o in objects.iter_mut().filter(|o| o.kind == "batch-script") {
        if let Body::Text { text, .. } = &mut o.body {
            *text = text.replacen("# pact/replica: 0\n", "# pact/replica: 0\n# pact/drained: true\n", 1);
        }
    }
    // And a job of the next revision starts beside it, under generation 4.
    let mut next = objects.clone();
    for o in &mut next {
        if let Body::Text { text, .. } = &mut o.body {
            *text = text.replace(&lock.short(), "0123456789ab").replace("# pact/generation: 3", "# pact/generation: 4").replace("# pact/drained: true\n", "");
        }
    }
    objects.extend(next);
    let o = slurm().observe(&objects, &record_of(&c));
    let seen: Vec<(Option<&str>, Option<u64>, bool)> = o.units.iter().map(|u| (u.revision.as_deref(), u.generation, u.drained)).collect();
    let mut want = [(Some(lock.short()), Some(3), true), (Some("0123456789ab".to_string()), Some(4), false)];
    want.sort();
    assert_eq!(seen, want.iter().map(|(r, g, d)| (r.as_deref(), *g, *d)).collect::<Vec<_>>());
}

#[test]
fn a_replacement_job_is_the_same_render_under_a_new_job_name() {
    let c = example();
    let (rd, lock) = compile(&c, "chat-pp2");
    let set = run(&rd, &lock, record_of(&c));
    let script = text(set.targets[0].objects.iter().find(|o| o.kind == "batch-script").unwrap());
    let again = rotated(&script, &record_of(&c), 2).expect("a job-name line");
    // The same lines in the same order, but the job name, and the pin to the
    // machines the old job holds through the overlap.
    let kept: Vec<String> = script
        .lines()
        .filter(|l| !l.starts_with("#SBATCH --nodelist="))
        .map(|l| if l == "#SBATCH --job-name=chat-pp2-stages" { "#SBATCH --job-name=chat-pp2-stages-r2".to_string() } else { l.to_string() })
        .collect();
    assert_eq!(again.lines().collect::<Vec<_>>(), kept);
    assert!(script.contains("#SBATCH --nodelist=node-b1,node-b2") && !again.contains("--nodelist"), "{again}");
    assert!(again.contains("bash chat-pp2-stages.ranks.sh") && again.contains("#SBATCH --switches=1"), "the same rank script, kept inside one rack:\n{again}");
    assert_eq!(rotated(&script, &record_of(&c), 0), None, "rotation 0 is the job itself");
}

#[test]
fn every_launch_variable_the_scheduler_gives_is_its_own_or_a_literal() {
    // local-rank: one task per machine, written by this record, so a literal.
    let c = example();
    let rec = record_of(&c);
    assert_eq!(rec.supplies.get("local-rank").map(|s| s.reads_as.as_str()), Some("0"));
    assert!(rec.slots["tasks-per-node"].iter().all(|a| a.path.ends_with("={}")));
    let (mut rd, lock) = compile(&c, "chat-pp2");
    rd.pools[0].engine.launch.as_mut().unwrap().workers.extend(["--local-rank".to_string(), "var:local-rank".to_string()]);
    let set = run(&rd, &lock, rec);
    let ranks = text(set.targets[0].objects.iter().find(|o| o.kind == "rank-script").unwrap());
    assert!(ranks.lines().any(|l| l.starts_with("1) exec ") && l.contains("--local-rank 0")), "{ranks}");
}
