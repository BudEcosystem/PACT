//! **The IR is a compiled artefact keyed by `(spec digest, lock digest)`**
//! (docs/102 §7 preamble, AD-10; plan §0 rule 5, §2.3 "Artefact", slice S1).
//!
//! - The same deployment builds byte-identical IR JSON every time, and from
//!   any directory `pact` is run in.
//! - Its key is the deployment's digest (what `pact compile` prints as
//!   `digest`) and the lock `pact compile` labels the revision with: its
//!   lock's digest when locked, and unlocked the lock `pact check --lock`
//!   would write (what its rendered objects and observed metrics name), so
//!   `pact ir` and `pact propose` give one key for one revision
//!   (integration, S4-R3).
//! - Building it moves no lock: `pact check --lock` writes the same lock
//!   after `pact ir --into` as before it, and the lock's inputs never name
//!   the IR's table.
//! - It is no kind: no schema group describes it and no catalogue folder
//!   holds it.
//! - `--into DIR` writes `ir-<spec 12>-<lock 12>.json` and nothing
//!   else; a second run reads it back; a file whose bytes are not the
//!   rebuild's is refused (`ir/a-cached-ir-that-is-not-its-key`) and left as
//!   it is; one written in an IR version this `pact` does not read is
//!   refused (`ir/an-ir-this-consumer-does-not-read`).
//!
//! Mutations, measured (in `crates/pact-cli/src/serving/ir.rs`):
//! - `--into` not comparing a cached file with the rebuild: the
//!   tampered-cache assertions fail;
//! - the key leaving the lock out when the deployment is unlocked
//!   (`inputs.lock = rd.revision.locked.then_some(&compiled.lock)`): the
//!   unlocked key assertion fails.

mod serving_support;

use std::path::Path;

use pact_ir::ir::{A_CACHED_IR_THAT_IS_NOT_ITS_KEY, AN_IR_THIS_CONSUMER_DOES_NOT_READ};
use serving_support::{compile, copy_tree, edited_example, example, fresh, ir, repo, run_in};

#[test]
fn the_same_deployment_builds_the_same_bytes_from_anywhere() {
    let d = example().join("deployments/chat-b-pd");
    let a = ir(&d, &["--json", "--target", "aibrix"]);
    let b = ir(&d, &["--json", "--target", "aibrix"]);
    assert!(a.ok(), "{}", a.stderr);
    assert_eq!(a.stdout, b.stdout, "twice, byte for byte");
    // From another directory, the deployment named relative to it.
    let from = repo().join("crates/pact-cli");
    let c = run_in(Some(&from), &["ir", "../../examples/serving/deployments/chat-b-pd", "--json", "--target", "aibrix"]);
    assert!(c.ok(), "{}", c.stderr);
    assert_eq!(a.stdout, c.stdout, "from another directory, byte for byte");
    // And from a copy of the catalogue somewhere else.
    let copy = fresh("ir-copy");
    copy_tree(&example(), &copy);
    let d = ir(copy.join("deployments/chat-b-pd"), &["--json", "--target", "aibrix"]);
    assert_eq!(a.stdout, d.stdout, "from a copy of the catalogue, byte for byte");
}

#[test]
fn the_key_is_the_spec_digest_and_the_lock_digest() {
    let d = example().join("deployments/chat-b-pd");
    let compiled = compile(&d).json();
    let built = ir(&d, &["--json"]).json();
    assert_eq!(built["key"]["spec"], compiled["digest"], "the spec is the deployment's digest");
    assert_eq!(compiled["revision"]["locked"], false);
    let unlocked = built["key"]["lock"].clone();
    assert!(unlocked.as_str().is_some_and(|l| l.starts_with("sha256:")), "an unlocked deployment's IR is keyed by the lock it would be given");

    let copy = edited_example(&[]);
    let locked = run_in(None, &["check", "--lock", &format!("{copy}/deployments/chat-b-pd")]);
    assert!(locked.ok(), "{}", locked.stderr);
    let compiled = compile(format!("{copy}/deployments/chat-b-pd")).json();
    assert_eq!(compiled["revision"]["locked"], true);
    let built = ir(format!("{copy}/deployments/chat-b-pd"), &["--json"]).json();
    assert_eq!(built["key"]["spec"], compiled["digest"]);
    assert_eq!(built["key"]["lock"], compiled["revision"]["lock"], "a locked deployment's IR is keyed by its lock");
    assert_eq!(built["key"]["lock"], unlocked, "locking writes the lock the unlocked IR was keyed by");
    assert!(built["key"]["lock"].as_str().is_some_and(|l| l.starts_with("sha256:")));
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn into_writes_one_artefact_and_checks_it_on_the_next_run() {
    let copy = edited_example(&[]);
    let deployment = format!("{copy}/deployments/chat-b-pd");
    let locked = run_in(None, &["check", "--lock", &deployment]);
    assert!(locked.ok(), "{}", locked.stderr);
    let lock_before = std::fs::read(format!("{deployment}/lock.yaml")).unwrap();
    let built = ir(&deployment, &["--json"]).json();
    let short = |k: &str| built["key"][k].as_str().unwrap().trim_start_matches("sha256:")[..12].to_string();
    let name = format!("ir-{}-{}.json", short("spec"), short("lock"));

    let dir = fresh("ir-into");
    let into = dir.join("artefacts");
    let first = ir(&deployment, &["--into", into.to_str().unwrap()]);
    assert!(first.ok(), "{}", first.stderr);
    assert_eq!(files_in(&into), vec![name.clone()], "one file, named by its key");
    assert!(first.stdout.contains("the IR is written to"), "{}", first.stdout);
    let file = into.join(&name);
    let written = std::fs::read_to_string(&file).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&written).unwrap(), built, "the artefact is the IR");

    let second = ir(&deployment, &["--into", into.to_str().unwrap()]);
    assert!(second.ok(), "{}", second.stderr);
    assert!(second.stdout.contains("already at"), "{}", second.stdout);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);

    // Building the IR moved no lock.
    assert_eq!(std::fs::read(format!("{deployment}/lock.yaml")).unwrap(), lock_before);
    let relock = run_in(None, &["check", "--lock", &deployment]);
    assert!(relock.ok(), "{}", relock.stderr);
    assert_eq!(std::fs::read(format!("{deployment}/lock.yaml")).unwrap(), lock_before, "the lock is the same after the IR was built");

    // A tampered cache is refused and left as it is.
    let tampered = written.replacen("\"deployment\": \"chat-b-pd\"", "\"deployment\": \"chat-b-pd \"", 1);
    assert_ne!(tampered, written);
    std::fs::write(&file, &tampered).unwrap();
    let third = ir(&deployment, &["--into", into.to_str().unwrap()]);
    assert_eq!(third.code, 1, "{}", third.stderr);
    assert_eq!(third.count(A_CACHED_IR_THAT_IS_NOT_ITS_KEY), 1, "{}", third.stderr);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), tampered, "never overwritten");

    // One in an IR version this `pact` does not read.
    std::fs::write(&file, written.replacen("\"ir\": 1", "\"ir\": 99", 1)).unwrap();
    let fourth = ir(&deployment, &["--into", into.to_str().unwrap()]);
    assert_eq!(fourth.code, 1);
    assert_eq!(fourth.count(AN_IR_THIS_CONSUMER_DOES_NOT_READ), 1, "{}", fourth.stderr);
    assert_eq!(fourth.count(A_CACHED_IR_THAT_IS_NOT_ITS_KEY), 0);
}

#[test]
fn the_ir_is_no_kind_and_no_lock_input() {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    for g in schema.groups() {
        let words: Vec<&str> = g.name.split('-').collect();
        assert!(!words.contains(&"ir") && !g.name.contains("optimiser"), "the schema describes the IR: {}", g.name);
    }
    // No catalogue folder for it: a folder `ir/` in a catalogue is no section.
    let copy = edited_example(&[]);
    std::fs::create_dir_all(format!("{copy}/ir")).unwrap();
    std::fs::write(format!("{copy}/ir/chat-a.yaml"), "nodes: []\n").unwrap();
    let said = serving_support::check(&copy);
    assert!(!said.ok, "a catalogue folder `ir/` is not a place for the IR");
    // The lock's inputs: the spec files a revision reads, never the IR's table.
    let lock = std::fs::read_to_string(repo().join("crates/pact-loader/src/serving/lock.rs")).unwrap();
    assert!(lock.contains("spec/serving-fit.yaml"), "the lock reads its spec tables");
    assert!(!lock.contains("serving-ir.yaml"), "the IR's table is not an input of a revision's lock");
}
