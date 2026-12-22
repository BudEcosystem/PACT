//! What a catalogue names is written into paths, commands and listening
//! sockets, so `pact check` refuses, at its own line, a name or a number that
//! could not stand there: a dot in a name that is one part of a dotted path,
//! a port no machine has or two of one process, a machine that is no host, a
//! variable that is no variable. A route is billed by the request that takes
//! it, and a machine written in an agent's tree is refused as one.

mod serving_support;
use serving_support::*;

const DOTTED: &str = "serving/a-name-with-a-dot-in-it";
const PORT: &str = "serving/a-port-nothing-can-listen-on";
const HOST_NAME: &str = "serving/a-name-the-host-cannot-hold";
const BILLED_TWICE: &str = "serving/prompt-billed-twice";

/// Mutation, measured: leaving any one section out of `dotted` lets that
/// name through and fails this.
#[test]
fn a_name_that_is_one_part_of_a_path_holds_no_dot() {
    const PP2: &str = "deployments/chat-pp2/deployment.yaml";
    const B: &str = "deployments/chat-b-pd/deployment.yaml";
    for (what, edits) in [
        ("The pool", vec![(PP2, "  stages:\n    engine", "  stages.a:\n    engine"), (PP2, "    stages: {at-least", "    stages.a: {at-least")]),
        (
            "The work",
            vec![
                (PP2, "  read-prompt: {kind", "  read.prompt: {kind"),
                (PP2, "can-run: [read-prompt", "can-run: [read.prompt"),
                (PP2, "runs: [read-prompt", "runs: [read.prompt"),
                (PP2, "starts-at: read-prompt", "starts-at: read.prompt"),
                (PP2, "{from: read-prompt", "{from: read.prompt"),
            ],
        ),
        ("The kept state", vec![(B, "  conversations:\n", "  conversations.b: {kind: kv}\n  conversations:\n")]),
    ] {
        // The first `runs:` in the text is the one inside `can-run:` for no
        // file here; each edit is the text's first match.
        let said = check(edited_example(&edits));
        assert_refused(&said, DOTTED);
        assert!(said.stdout.contains(what), "{what}: {}", said.stdout);
    }
    // A setting's name is the last part of its path, and holds dots.
    assert_clean(&check(example()));
}

/// Mutations, measured: comparing with no number fails the second port;
/// taking 65536 fails the first.
#[test]
fn a_port_is_one_a_machine_has_and_one_of_a_kind() {
    let engine = "engines/token-engine-a.yaml";
    let text = std::fs::read_to_string(example().join(engine)).unwrap();
    let at = text.find("\nports:").expect("the engine lists its ports");
    let line = text[at..].lines().find(|l| l.contains("number:")).unwrap().to_string();
    let number: String = line.split("number:").nth(1).unwrap().trim().chars().take_while(char::is_ascii_digit).collect();
    let high = line.replace(&number, "70000");
    assert_refused(&check(edited_example(&[(engine, &line, &high)])), PORT);
    let twice = format!("{line}\n  second: {{number: {number}, serves: [metrics], source: \"the engine's manual (illustrative)\"}}");
    assert_refused(&check(edited_example(&[(engine, &line, &twice)])), PORT);
}

/// Mutation, measured: allowing `/` in a machine's name fails this; so does
/// not reading `env:`.
#[test]
fn a_machine_is_named_as_a_host_and_a_variable_as_a_variable() {
    for name in ["\"../../../tmp/x\"", "\"node b1\"", "\"node-b1;reboot\"", "\"-b1\""] {
        let said = check(edited_example(&[("clusters/site-b/probed.yaml", "  node-b1:", &format!("  {name}:"))]));
        assert_refused(&said, HOST_NAME);
        assert!(said.stdout.contains("clusters/site-b/probed.yaml"), "{}", said.stdout);
    }
    assert_clean(&check(edited_example(&[("clusters/site-b/probed.yaml", "  node-b1:", "  node-b1.rack-2:")])));
    let engine = "engines/token-engine-a.yaml";
    let text = std::fs::read_to_string(example().join(engine)).unwrap();
    let bad = "\"A=1 B\": one";
    let said = if text.contains("\nenv:\n") {
        check(edited_example(&[(engine, "\nenv:\n", &format!("\nenv:\n  {bad}\n"))]))
    } else {
        check(edited_example(&[(engine, "\nimage:", &format!("\nenv: {{{bad}}}\nimage:"))]))
    };
    assert_refused(&said, HOST_NAME);
}

/// `per-node: 0` is a cluster with no such device on a machine, not a
/// division by it. Mutation, measured: reading the zero panics.
#[test]
fn a_class_with_no_device_on_a_machine_is_no_panic() {
    let cluster = std::fs::read_to_string(example().join("clusters/site-b/cluster.yaml")).unwrap();
    let line = cluster.lines().find(|l| l.contains("per-node:")).unwrap().to_string();
    let digits: String = line.split("per-node:").nth(1).unwrap().trim().chars().take_while(char::is_ascii_digit).collect();
    let none = line.replacen(&format!("per-node: {digits}"), "per-node: 0", 1);
    let r = run_in(None, &["check", &edited_example(&[("clusters/site-b/cluster.yaml", &line, &none)])]);
    assert!((0..=1).contains(&r.code), "{}\n{}", r.stdout, r.stderr);
    assert!(!r.stderr.contains("panicked"), "{}", r.stderr);
}

/// Two ways in, each billing its own caller's prompt once, are two requests;
/// one way that bills it twice is one paying twice — refused by the check,
/// and not only by the walker's plan.
///
/// Mutation, measured: counting over the whole route refuses the first.
#[test]
fn a_prompt_is_billed_once_for_each_way_in() {
    const D: &str = "deployments/chat-pp2/deployment.yaml";
    let step = "    - {from: read-prompt, to: write-answer}\n";
    let work = "  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}\n";
    let again = "  read-again: {kind: prefill, counted-in: tokens, hands-on-every: request}\n";
    let base = [
        (D, work, format!("{work}{again}")),
        (D, "can-run: [read-prompt, write-answer]", "can-run: [read-prompt, write-answer, read-again]".to_string()),
        (D, "    runs: [read-prompt, write-answer]", "    runs: [read-prompt, write-answer, read-again]".to_string()),
    ];
    let with = |more: &[(&'static str, &'static str, String)]| {
        let all: Vec<(&str, &str, &str)> = base.iter().chain(more).map(|(f, a, b)| (*f, *a, b.as_str())).collect();
        edited_example(&all)
    };
    let two_ways = with(&[
        (D, "  starts-at: read-prompt\n", "  starts-at: read-prompt\n  also-starts-at: [read-again]\n".to_string()),
        (D, step, "    - {from: read-prompt, to: write-answer, bills: prompt}\n    - {from: read-again, to: write-answer, bills: prompt}\n".to_string()),
    ]);
    let said = check(&two_ways);
    assert_eq!(said.count(BILLED_TWICE), 0, "{}", said.stdout);
    assert!(said.ok, "{}", said.stdout);
    let walked = run_in(None, &["walk", &format!("{two_ways}/deployments/chat-pp2"), "--json"]);
    assert_eq!(walked.code, 0, "{}", walked.stderr);
    let plan = walked.json();
    assert_eq!(plan["billing"]["prompt"], 1, "{plan:#}");
    assert_eq!(plan["also-starts-at"][0], "read-again", "{plan:#}");

    let one_way = with(&[(D, step, "    - {from: read-prompt, to: read-again, bills: prompt}\n    - {from: read-again, to: write-answer, bills: all}\n".to_string())]);
    assert_refused(&check(&one_way), BILLED_TWICE);
}

/// The host's half in an agent's tree is refused as a machine there, whether
/// it is a folder or a key. Mutation, measured: dropping the branch reports
/// `schema/unknown-field`, which offers a workspace's own fields instead.
#[test]
fn a_machine_in_an_agents_tree_is_refused_as_one() {
    const RULE: &str = "schema/a-machine-in-the-tree";
    let desk = || {
        let to = fresh("desk");
        copy_tree(&repo().join("examples/refund-desk"), &to);
        to
    };
    for folder in ["deployments", "engines", "clusters", "records"] {
        let to = desk();
        let file = if folder == "records" { "render-targets/a.yaml" } else { "a.yaml" };
        let path = to.join(folder).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "description: a machine\n").unwrap();
        let said = check(&to);
        assert_refused(&said, RULE);
        assert_eq!(said.count("schema/unknown-field"), 0, "{}", said.stdout);
    }
    let to = desk();
    let file = to.join("workspace.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{text}\nclusters: {{site: {{description: a machine}}}}\n")).unwrap();
    assert_refused(&check(&to), RULE);
}
