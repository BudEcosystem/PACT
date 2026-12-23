//! **`pact observe`** (plan §3.7, §4.6): `pact observe <DEPLOYMENT> --target
//! <T> --objects <FOLDER> [--json]` reads a target's objects from a folder —
//! the folder `pact render --to` wrote, or the target's own objects — and
//! prints what the target's renderer reads back, in the observed-state
//! file's form (`deployment`, `units`, `co-writers`, `splits`,
//! `gateway-replicas`, `fields`), ready to be laid into an observed state.
//! A unit the engine agent drained (`pact/drained: yes` on its pods) is
//! printed drained. Misuse exits 2, with one diagnostic; an object that does
//! not read exits 1.
//!
//! Mutations, measured (in `crates/pact-cli/src/serving/observe.rs`):
//! reading only `.yaml` files (not `.yml`) fails
//! `a_drained_unit_is_printed_drained`; not stepping into `<target>/` of a
//! `pact render --to` folder fails `what_a_render_wrote_is_read_back` (its
//! `render.json` does not read as an object); dropping the `--objects`
//! check fails `the_command_misused_says_so`.

mod serving_support;

use serde_json::{Value, json};
use serving_support::*;

const D: &str = "examples/serving/deployments/chat-b-pd";

/// `pact render D --target lws --to <fresh>`; the folder.
fn rendered() -> std::path::PathBuf {
    let to = fresh("observe").join("out");
    let r = run_in(None, &["render", D, "--target", "lws", "--to", &to.to_string_lossy()]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    to
}

#[test]
fn what_a_render_wrote_is_read_back() {
    let to = rendered();
    let v = run_json(&["observe", D, "--target", "lws", "--objects", &to.to_string_lossy()]);
    let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["observed-version", "deployment", "units", "co-writers", "splits", "gateway-replicas", "fields"]);
    assert_eq!(v["deployment"], json!("chat-b-pd"));
    let units = v["units"].as_array().unwrap();
    assert_eq!(units.iter().map(|u| u["pool"].clone()).collect::<Vec<_>>(), [json!("readers"), json!("writers")]);
    let revision = units[0]["revision"].as_str().unwrap().to_string();
    assert_eq!(revision.len(), 12);
    assert!(units.iter().all(|u| u["revision"] == json!(revision) && u["drained"] == json!(false) && u["generation"].is_null()));
    let text = run_in(None, &["observe", D, "--target", "lws", "--objects", &to.to_string_lossy()]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stdout.starts_with("observed chat-b-pd on lws: 2 object(s), 2 unit(s)"), "{}", text.stdout);
}

#[test]
fn a_drained_unit_is_printed_drained() {
    let to = rendered();
    let objects = fresh("observe-objects");
    for e in std::fs::read_dir(to.join("lws")).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        // The engine agent's mark, beside the pool's label, at its indent.
        let text: String = text
            .lines()
            .flat_map(|l| {
                let mut out = vec![l.to_string()];
                if l.trim() == "\"pact/pool\": \"readers\"" {
                    out.push(format!("{}\"pact/drained\": \"yes\"", &l[..l.len() - l.trim_start().len()]));
                }
                out
            })
            .map(|l| l + "\n")
            .collect();
        let name = e.path().with_extension("yml");
        std::fs::write(objects.join(name.file_name().unwrap()), text).unwrap();
    }
    let v: Value = run_json(&["observe", D, "--target", "lws", "--objects", &objects.to_string_lossy()]);
    let drained: Vec<(Value, Value)> = v["units"].as_array().unwrap().iter().map(|u| (u["pool"].clone(), u["drained"].clone())).collect();
    assert_eq!(drained, [(json!("readers"), json!(true)), (json!("writers"), json!(false))], "{v:#}");
}

#[test]
fn the_command_misused_says_so() {
    let to = rendered();
    let to = to.to_string_lossy().into_owned();
    for (args, rule) in [
        (vec!["observe", D, "--objects", to.as_str()], "cli/no-such-target"),
        (vec!["observe", D, "--target", "lws"], "cli/observe-needs-objects"),
        (vec!["observe", D, "--target", "nowhere", "--objects", to.as_str()], "cli/no-such-target"),
        (vec!["observe", "examples/serving", "--target", "lws", "--objects", to.as_str()], "cli/observe-needs-a-deployment"),
    ] {
        let r = run_in(None, &args);
        assert_eq!(r.code, 2, "{args:?}\n{}", r.stderr);
        assert_eq!(r.count(rule), 1, "{args:?}\n{}", r.stderr);
        assert!(r.stdout.is_empty(), "{args:?}: {}", r.stdout);
    }
}

#[test]
fn an_object_that_does_not_read_is_refused() {
    let objects = fresh("observe-bad");
    std::fs::write(objects.join("thing.yaml"), "spec: {replicas: 1}\n").unwrap();
    let r = run_in(None, &["observe", D, "--target", "lws", "--objects", &objects.to_string_lossy()]);
    assert_eq!(r.code, 1, "{}", r.stderr);
    assert_eq!(r.count("cli/an-object-that-does-not-read"), 1, "{}", r.stderr);
}
