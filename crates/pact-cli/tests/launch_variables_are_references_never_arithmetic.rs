//! **Launch variables are references, never arithmetic** (docs/102 §4.5,
//! §15 test 31; the checker's half — each renderer refuses `$((` in what it
//! would write on its own).
//!
//! An engine record's `launch.leader`, `launch.workers` and `env:` values,
//! and a render-target record's `supplies:`, are plain text or references
//! from the closed roots of `spec/serving-fit.yaml` `references:` — `var:`
//! naming a variable of `launch-variables:`, `model.<fact>`, `settings.`,
//! `port:` and `storage:` naming what the engine, the rows and the cluster
//! declare. The checker refuses:
//!
//! - a `var:` outside the kernel, a value written as a reference under a root
//!   that is not one, and a `supplies:` key that is no launch variable, as
//!   `serving/a-launch-variable-outside-the-kernel`;
//! - a `port:`, `settings.`, `model.<fact>` or `storage:` reference to
//!   nothing declared, as `serving/a-name-for-nothing`;
//! - `$((` anywhere in an engine or render-target record, as
//!   `serving/launch-arithmetic-in-a-record`.
//!
//! The fixture is `examples/serving`, whose engines carry launches.
//!
//! Mutations, measured on `crates/pact-loader/src/serving/launch.rs`: accept
//! `$((` (skip `arithmetic`) and `arithmetic_in_an_engine_launch_is_refused`
//! and `arithmetic_in_a_render_target_record_is_refused` fail; accept any
//! `var:` and `a_variable_outside_the_kernel_is_refused` (with the baseline
//! test, which writes one) fails; drop
//! `looks_like_a_reference` (every unknown root is plain text) and
//! `a_root_outside_the_closed_list_is_refused` fails; skip
//! `deployment_facts` and `a_model_fact_no_row_records_is_refused` and
//! `a_storage_place_one_cluster_lacks_is_refused_for_that_cluster` fail;
//! skip `supplied` and `a_supplied_variable_outside_the_kernel_is_refused`
//! fails; push without `decide_on` and
//! `a_baseline_engine_reports_and_does_not_refuse` fails.

mod serving_support;

use std::path::Path;

use serving_support::{assert_clean, assert_refused, check, edited_example, example};

const ENGINE: &str = "engines/token-engine-a.yaml";
const OUTSIDE: &str = "serving/a-launch-variable-outside-the-kernel";
const NOTHING: &str = "serving/a-name-for-nothing";
const ARITHMETIC: &str = "serving/launch-arithmetic-in-a-record";
const LEADER: &str = "--devices, \"var:devices-per-node\", --tp";
const ENV: &str = "ENGINE_METRICS_PORT: \"port:metrics\"";

fn leader(last: &str) -> String {
    format!("--devices, \"{last}\", --tp")
}

#[test]
fn the_examples_launches_are_clean() {
    assert_clean(&check(example()));
}

#[test]
fn a_variable_outside_the_kernel_is_refused() {
    let said = check(edited_example(&[(
        ENGINE,
        LEADER,
        &leader("var:devices-per-nod"),
    )]));
    assert_refused(&said, OUTSIDE);
    assert_eq!(said.count(OUTSIDE), 1, "{}", said.stdout);
    for words in [
        "'var:devices-per-nod' in `launch.leader` of the engine record 'token-engine-a' names no launch variable",
        "rank, node-rank, nodes, devices-per-node",
        "`var:devices-per-node`",
    ] {
        assert!(
            said.stdout.contains(words),
            "missing {words:?}:\n{}",
            said.stdout
        );
    }
}

#[test]
fn a_root_outside_the_closed_list_is_refused() {
    let said = check(edited_example(&[(
        ENGINE,
        ENV,
        "ENGINE_METRICS_PORT: \"ports:metrics\"",
    )]));
    assert_refused(&said, OUTSIDE);
    assert!(
        said.stdout.contains("`ports:` is no root a launch may refer to: the roots are `var:`, `model.`, `settings.`, `port:`, `storage:`"),
        "{}",
        said.stdout
    );
}

#[test]
fn arithmetic_in_an_engine_launch_is_refused() {
    let said = check(edited_example(&[(
        ENGINE,
        LEADER,
        &leader("$((var:nodes * 8))"),
    )]));
    assert_refused(&said, ARITHMETIC);
    assert!(
        said.stdout.contains("computes with `$((`"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("`var:world-size`"),
        "the fix names the variable:\n{}",
        said.stdout
    );
}

#[test]
fn a_port_the_engine_does_not_declare_is_refused() {
    let said = check(edited_example(&[(
        ENGINE,
        ENV,
        "ENGINE_METRICS_PORT: \"port:metrcs\"",
    )]));
    assert_refused(&said, NOTHING);
    assert!(
        said.stdout.contains("Write `port:metrics`"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_setting_the_engine_does_not_list_is_refused() {
    let said = check(edited_example(&[(
        ENGINE,
        LEADER,
        &leader("settings.batch.max-runing"),
    )]));
    assert_refused(&said, NOTHING);
    assert!(
        said.stdout.contains("Write `settings.batch.max-running`"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_model_fact_no_row_records_is_refused() {
    let said = check(edited_example(&[(
        ENGINE,
        LEADER,
        &leader("model.fingerprint"),
    )]));
    assert_refused(&said, NOTHING);
    assert!(
        said.stdout
            .contains("the row of 'chat-model-a', which pool"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("facts: {fingerprint:"),
        "{}",
        said.stdout
    );
}

/// Site A declares `caches`; site B does not. Only the deployment on site B
/// is refused.
#[test]
fn a_storage_place_one_cluster_lacks_is_refused_for_that_cluster() {
    let said = check(edited_example(&[(
        ENGINE,
        ENV,
        "ENGINE_METRICS_PORT: \"storage:caches\"",
    )]));
    assert_refused(&said, NOTHING);
    assert!(
        said.stdout.contains("the cluster 'site-b'"),
        "{}",
        said.stdout
    );
    assert!(
        !said.stdout.contains("the cluster 'site-a'"),
        "{}",
        said.stdout
    );
}

/// The first render-target record that supplies a variable, with that
/// variable renamed, or its value made a sum.
fn supplies_edited(to: impl Fn(&str, &str) -> (String, String)) -> String {
    let folder = example().join("records/render-targets");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".yaml"))
        .collect();
    names.sort();
    for name in names {
        let text = std::fs::read_to_string(folder.join(&name)).unwrap();
        let Some(at) = text.find("\nsupplies:\n  ") else {
            continue;
        };
        let line = text[at + "\nsupplies:\n".len()..]
            .lines()
            .next()
            .unwrap()
            .to_string();
        let Some((key, rest)) = line.trim_start().split_once(": ") else {
            continue;
        };
        let (from, into) = to(key, rest);
        let file = format!("records/render-targets/{name}");
        assert!(Path::new(&example().join(&file)).exists());
        return edited_example(&[(&file, &from, &into)]);
    }
    panic!("no render-target record in examples/serving supplies a variable");
}

#[test]
fn a_supplied_variable_outside_the_kernel_is_refused() {
    let said = check(supplies_edited(|key, rest| {
        (format!("  {key}: {rest}"), format!("  {key}-x: {rest}"))
    }));
    assert_refused(&said, OUTSIDE);
    assert!(
        said.stdout.contains("which is no launch variable"),
        "{}",
        said.stdout
    );
}

#[test]
fn arithmetic_in_a_render_target_record_is_refused() {
    let said = check(supplies_edited(|key, rest| {
        let value = rest
            .strip_prefix("{as: \"")
            .and_then(|v| v.split_once('"'))
            .map(|(v, _)| v.to_string())
            .expect("a supplied variable is written `{as: \"…\", …}`");
        (
            format!("  {key}: {{as: \"{value}\""),
            format!("  {key}: {{as: \"$((RANK + 1))\""),
        )
    }));
    assert_refused(&said, ARITHMETIC);
    assert!(
        said.stdout.contains("under `records/render-targets/`"),
        "{}",
        said.stdout
    );
}

#[test]
fn a_baseline_engine_reports_and_does_not_refuse() {
    let said = check(edited_example(&[
        (ENGINE, "record-basis: exact", "record-basis: baseline"),
        (ENGINE, LEADER, &leader("var:devices-per-nod")),
    ]));
    assert_eq!(said.severity_of(OUTSIDE), Some("note"), "{}", said.stdout);
}
