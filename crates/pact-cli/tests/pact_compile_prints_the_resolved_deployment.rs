//! **`pact compile`** (plan §7): a deployment's folder prints its resolved
//! form as JSON, a catalogue prints every deployment's keyed by name, the same
//! bytes from any directory and every time; and a deployment is refused only
//! for an error in what it reads.
//!
//! Mutations, measured (in `crates/pact-cli/src/serving/mod.rs`):
//! - `lies_in` answering `true` for every file (every error of the catalogue
//!   refuses every deployment): `an_error_elsewhere_refuses_nothing_here` fails;
//! - `lies_in` answering `false` (no error refuses anything):
//!   `an_error_in_what_it_reads_refuses_it` fails;
//! - `check_deployment` printing every diagnostic of the catalogue:
//!   `checking_a_deployment_folder_says_only_what_it_reads` fails.

mod serving_support;

use serving_support::*;

#[test]
fn a_deployment_compiles_to_json_the_same_every_time_and_from_anywhere() {
    let one = compile("examples/serving/deployments/chat-b-pd");
    assert!(one.ok(), "{}", one.stderr);
    let v = one.json();
    assert_eq!(v["resolved-version"], 2, "phases 3-4 moved the shape to 2");
    assert_eq!(v["deployment"], "chat-b-pd");
    assert_eq!(v["revision"]["locked"], false);
    assert!(v["digest"].as_str().unwrap().starts_with("sha256:"));
    assert_eq!(compile("examples/serving/deployments/chat-b-pd").stdout, one.stdout);
    let elsewhere = run_in(Some(&example().join("deployments")), &["compile", "chat-b-pd"]);
    assert!(elsewhere.ok(), "{}", elsewhere.stderr);
    assert_eq!(elsewhere.stdout, one.stdout, "the same bytes from another directory");
    let absolute = compile(example().join("deployments/chat-b-pd"));
    assert_eq!(absolute.stdout, one.stdout, "the same bytes from an absolute path");
}

#[test]
fn a_catalogue_compiles_every_deployment_keyed_by_name() {
    let all = compile("examples/serving");
    assert!(all.ok(), "{}", all.stderr);
    let v = all.json();
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert!(keys.len() >= 10);
    assert!(keys.windows(2).all(|w| w[0] < w[1]), "sorted by name");
    assert_eq!(v["chat-a"]["deployment"], "chat-a");
}

#[test]
fn an_error_elsewhere_refuses_nothing_here() {
    let copy = edited_example(&[("engines/decision-engine.yaml", "build: {version: \"0.9\"}", "build: {}")]);
    let whole = check(&copy);
    assert!(!whole.ok, "the catalogue has an error");
    let chat = compile(format!("{copy}/deployments/chat-a"));
    assert!(chat.ok(), "chat-a reads nothing of the decision engine:\n{}", chat.stderr);
}

#[test]
fn an_error_in_what_it_reads_refuses_it() {
    let copy = edited_example(&[("engines/token-engine-a.yaml", "build: {version: \"1.4\"}", "build: {}")]);
    let chat = compile(format!("{copy}/deployments/chat-a"));
    assert_eq!(chat.code, 1, "{}", chat.stdout);
    assert!(chat.stdout.is_empty(), "nothing is printed on stdout when refused");
    assert!(chat.count("schema/missing-field") >= 1, "{}", chat.stderr);
    let other = compile(format!("{copy}/deployments/chat-b-pd"));
    assert!(other.ok(), "chat-b-pd runs the other engine:\n{}", other.stderr);
}

#[test]
fn checking_a_deployment_folder_says_only_what_it_reads() {
    let copy = edited_example(&[("engines/decision-engine.yaml", "build: {version: \"0.9\"}", "build: {}")]);
    let mine = check(format!("{copy}/deployments/chat-a"));
    assert!(mine.ok && mine.told.is_empty(), "{}", mine.stdout);
    assert!(mine.stdout.contains("loaded cleanly"));
    let theirs = check(format!("{copy}/deployments/decide"));
    assert!(!theirs.ok, "{}", theirs.stdout);
    assert!(theirs.count("schema/missing-field") >= 1);
}

#[test]
fn a_path_that_is_no_catalogue_is_refused() {
    let r = run_in(None, &["compile", "examples/agent-catalogue"]);
    let r = if r.count("cli/not-a-catalogue") == 0 { run_in(None, &["compile", "crates"]) } else { r };
    assert_eq!(r.code, 2);
    assert_eq!(r.count("cli/not-a-catalogue"), 1, "{}", r.stderr);
}
