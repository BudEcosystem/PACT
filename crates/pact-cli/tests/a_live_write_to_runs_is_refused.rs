//! **A live write to `runs` is refused** (docs/102 §6.2, §8.1; docs/101 §6.3;
//! acceptance 102-12).
//!
//! What a pool runs, what it can run, the work itself, the models it loads
//! and the members of a unit say where each kind of work happens; changing
//! any of them can need a hand-off, a cache or a check nobody made. So a
//! `change` — something that happens while the deployment serves — whose
//! `writes:` is under `work`, a pool's `runs`, `can-run` or `models`, or a
//! unit's `members`, is refused with `serving/a-live-write-to-topology`;
//! such a move is a new revision of the deployment. A count
//! (`replicas.pools.<pool>`) or a setting may move live. A package's
//! `shape.changes` is held to the same rule, at the package's own line.
//!
//! The hole, measured before: `writes: pools.readers.runs` loaded clean.
//!
//! Mutation (docs/102 test 12: "let a verb change `runs` outside a
//! revision"), measured: drop the `["pools", _, "runs", ..]` arm of
//! `topology_part` in `serving/topology.rs` and
//! `a_change_that_writes_runs_is_refused` fails; drop the package walk in
//! `check` and `a_package_whose_change_writes_models_is_refused` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited, tree};

const TREE: &str = "serving-split";
const SPLIT: &str = "deployments/split/deployment.yaml";
const RULE: &str = "serving/a-live-write-to-topology";
const COUNT: &str = "writes: replicas.pools.readers";

#[test]
fn a_change_that_writes_a_count_is_clean() {
    assert_clean(&check(tree(TREE)));
}

#[test]
fn a_change_that_writes_runs_is_refused() {
    let said = check(edited(TREE, SPLIT, COUNT, "writes: pools.readers.runs"));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains("which says which work a pool does"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_change_that_writes_any_other_part_of_the_assignment_is_refused() {
    for path in [
        "pools.readers.can-run",
        "pools.readers.models",
        "pools.readers.unit.members",
        "work.read-input",
    ] {
        assert_refused(
            &check(edited(TREE, SPLIT, COUNT, &format!("writes: {path}"))),
            RULE,
        );
    }
}

#[test]
fn a_change_that_writes_a_setting_is_clean() {
    // A setting the engine lists, and binds `live`: what a change writes is
    // held to the record (below).
    assert_clean(&check(serving_support::edited_all(
        TREE,
        &[
            (SPLIT, COUNT, "writes: pools.readers.settings.memory.device-fraction"),
            (
                "engines/token-engine.yaml",
                "parallel-axes:\n",
                "settings:\n  memory.device-fraction:\n    source: the engine's manual, memory\n    \
                 bound-at: live\nparallel-axes:\n",
            ),
        ],
    )));
}

#[test]
fn a_package_whose_change_writes_models_is_refused() {
    let root = edited(TREE, SPLIT, COUNT, COUNT);
    let dir = std::path::Path::new(&root).join("packages/swap-models/1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("package.yaml"),
        "description: A package whose change moves the models a pool loads.\n\
         roles: [target]\n\
         shape:\n  changes:\n    - {does: rebalance-pools, writes: pools.target.models}\n\
         status: released\n",
    )
    .unwrap();
    let said = check(&root);
    assert_refused(&said, RULE);
    assert!(
        said.stdout.contains("packages/swap-models/1/package.yaml"),
        "{}",
        said.stdout
    );
}

// What a change writes is a path into the merged deployment, and is held to
// it. A parent of a topology field writes the field too; a path spelt with
// brackets or slashes, a pool the deployment lacks, or a setting no engine
// lists names nothing; and a setting the engine binds at `start` cannot move
// while serving.
//
// Mutation, measured: drop the three parent arms of `topology_part` and
// `a_parent_of_a_topology_field_is_refused` fails; make `live_writes` skip
// the `place_of` and pool lookups and `a_path_that_names_nothing_is_refused`
// fails; drop the `Lookup::Listed` arm and
// `a_live_write_to_a_setting_bound_at_start_is_refused` fails.

const CHAT_A: &str = "deployments/chat-a/deployment.yaml";

// `together` follows no signal here, so the change is its count's one
// writer (rule 5, `serving/two-writers-for-one-field`); the topology rule is
// what these tests hold.
fn with_change(writes: &str) -> serving_support::Outcome {
    check(serving_support::edited_example(&[
        (CHAT_A, "route:\n", &format!("changes: [{{does: scale, writes: \"{writes}\"}}]\nroute:\n")),
        (CHAT_A, "together: {at-least: 1, at-most: 4, follows: queue-depth}", "together: {at-least: 1, at-most: 4}"),
    ]))
}

#[test]
fn a_parent_of_a_topology_field_is_refused() {
    for writes in ["pools", "pools.together", "pools.together.unit"] {
        assert_refused(&with_change(writes), RULE);
    }
}

#[test]
fn a_path_that_names_nothing_is_refused() {
    for writes in [
        "pools.together.models[0]",
        "pools.together.models/",
        "pools/together/models",
        "pools.ghost.settings.batch.max-wait",
        "pools.together.settings.nosuch",
    ] {
        let out = with_change(writes);
        assert_refused(&out, "serving/a-name-for-nothing");
    }
}

#[test]
fn a_live_write_to_a_setting_bound_at_start_is_refused() {
    let out = with_change("pools.together.settings.batch.max-running");
    assert_refused(&out, "serving/bound-at-wider-than-the-engine");
}

#[test]
fn a_live_write_to_a_count_or_a_live_setting_is_clean() {
    for writes in ["replicas.pools.together", "pools.together.settings.batch.max-wait"] {
        let out = with_change(writes);
        assert!(out.ok, "{writes}: {}", out.stdout);
        assert_eq!(out.count("serving/a-name-for-nothing"), 0, "{}", out.stdout);
        assert_eq!(out.count(RULE), 0, "{}", out.stdout);
    }
}

// The run-time half (docs/102 §8.1 "What may change live", §15 test 12): an
// engine verb outside a revision that would write a topology field is
// refused by the fencing admission (`pact_control::change::fence::admit`),
// from `spec/serving-change.yaml` `topology:`. The same field written by a
// revision is admitted; a verb may still write a count or a live setting.
//
// Mutation (docs/102 test 12: "let a C7 verb change `runs` outside a
// revision"), measured: dropping the topology check of `admit` in
// `crates/pact-control/src/change/fence.rs` fails
// `a_verb_that_writes_runs_while_serving_is_refused` (it is then refused as
// a second writer, not as topology, and the rule assertion fails).

#[test]
fn a_verb_that_writes_runs_while_serving_is_refused() {
    use pact_control::change::fence::{Write, admit};
    use pact_control::observed::Observed;
    let o = Observed {
        time_sync: Some(true),
        ..Observed::default()
    };
    for path in ["pools.readers.runs", "pools.readers.can-run", "pools.readers.models", "pools.readers.unit.members", "work.read-input.kind"] {
        let by_verb = Write {
            path: path.into(),
            writer: "engine-agent".into(),
            verb: Some("replace-role".into()),
            ..Write::default()
        };
        let r = admit(&by_verb, &o).unwrap_err();
        assert_eq!(r.rule, RULE, "{path}");
        assert_eq!(r.path.as_deref(), Some(path));
        let by_revision = Write {
            path: path.into(),
            writer: "revision".into(),
            ..Write::default()
        };
        assert_eq!(admit(&by_revision, &o), Ok(()), "{path} as a revision");
    }
    let count = Write {
        path: "replicas.pools.readers.count".into(),
        writer: "count-lane".into(),
        verb: Some("scale".into()),
        ..Write::default()
    };
    assert_eq!(admit(&count, &o), Ok(()), "a verb may move a count");
}
