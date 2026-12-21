//! A hand-off protocol entry that does not read is refused, on the record
//! that writes it (docs/102 §6.6: a fixed set of moves, not an expression
//! language).
//!
//! An entry of `hand-off-protocol` — an engine's, or an engine plugin's
//! under `tokens:` — is moves the route walker makes: JSON pointers set from
//! `literal`, `minted`, `member` or `from-response`, one `copy` from the first
//! answer into the second request, facts asked of the chosen member, and an
//! `on-producer-failure`. `serving/a-protocol-entry-that-does-not-read`
//! refuses an entry the walker could not make: a pointer that is not RFC
//! 6901, a `member:` source no `member-facts` key answers, a source naming
//! nothing, a `copy` on an entry that sends both requests at once, a
//! `consumer-only` entry that sets something in the producer's request, one
//! pointer set both in `both-requests` and in one request, and an
//! `abort-consumer` with no call. Each mistake draws one refusal. An
//! `on-producer-failure` left out is `fail-consumer` and is not refused.
//!
//! The fixture is `tests/trees/serving-connectors` laid over a copy of
//! `examples/serving`; its four plugins check clean.
//!
//! Beside it, the phase-1 rule `serving/engine-state-with-no-protocol` keeps
//! refusing a hand-off of engine state nothing carries, and says which key it
//! wants: `protocol: kv/<connector>`.
//!
//! Mutation, measured: each condition of `serving::protocols::one` taken out
//! fails the test that writes it (measured for the pointer, the member fact,
//! the copy and the consumer-only conditions); refusing an absent
//! `on-producer-failure` fails `the_four_connectors_read`.

mod serving_support;

use std::path::PathBuf;

use serving_support::*;

const RULE: &str = "serving/a-protocol-entry-that-does-not-read";
const PLUGINS: &str = "records/engine-plugins";

fn laid(changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh("serving-connectors");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-connectors"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst
}

/// The plugin file of the tree whose entry is dispatched as `dispatch`, and
/// whose text holds `holding` (so no connector is named here).
fn plugin(dispatch: &str, holding: &str) -> String {
    let dir = tree("serving-connectors").join(PLUGINS);
    let mut found: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| {
            let t = std::fs::read_to_string(e.path()).unwrap();
            t.contains(&format!("dispatch: {dispatch}")) && t.contains(holding)
        })
        .map(|e| format!("{PLUGINS}/{}", e.file_name().to_string_lossy()))
        .collect();
    found.sort();
    found.into_iter().next().unwrap_or_else(|| panic!("a plugin dispatched as {dispatch} holding {holding:?}"))
}

/// The text of `file` in the tree from the line starting `first` up to the
/// line starting `upto` (or the end), to be cut out.
fn lines_from(file: &str, first: &str, upto: Option<&str>) -> String {
    let text = std::fs::read_to_string(tree("serving-connectors").join(file)).unwrap();
    let start = text.find(&format!("\n{first}")).map(|i| i + 1).unwrap_or_else(|| panic!("{first:?} in {file}"));
    let end = upto.and_then(|u| text[start..].find(&format!("\n{u}")).map(|i| start + i + 1)).unwrap_or(text.len());
    text[start..end].to_string()
}

fn refused_once(changes: &[(&str, &str, &str)], says: &str) {
    let out = check(laid(changes));
    assert_refused(&out, RULE);
    assert_eq!(out.count(RULE), 1, "{}", out.stdout);
    assert_eq!(out.told.iter().filter(|(s, _)| s == "error").count(), 1, "one mistake, one message:\n{}", out.stdout);
    assert!(out.stdout.contains(says), "{says:?} in:\n{}", out.stdout);
}

#[test]
fn the_four_connectors_read() {
    assert_clean(&check_with(&["--deny-warnings"], laid(&[])));
}

#[test]
fn a_pointer_that_is_not_rfc_6901_is_refused() {
    let p = plugin("sequential-forward", "copy:");
    refused_once(&[(&p, "          /max_tokens:", "          max_tokens:")], "is not a JSON pointer (RFC 6901)");
}

#[test]
fn a_member_source_no_fact_answers_is_refused() {
    let p = plugin("concurrent-rendezvous", "minted: u63");
    refused_once(&[(&p, "{member: bootstrap-port}", "{member: bootstrap-gate}")], "is the member fact 'bootstrap-gate'");
}

#[test]
fn a_source_that_names_nothing_is_refused() {
    let p = plugin("sequential-forward", "copy:");
    refused_once(&[(&p, "/max_tokens: {literal: 1}", "/max_tokens: {}")], "says no source for its value");
}

#[test]
fn a_copy_on_an_entry_that_sends_both_at_once_is_refused() {
    let p = plugin("concurrent-rendezvous", "minted: u63");
    refused_once(
        &[(&p, "      member-facts:", "      copy: {from-response: /a, to-request: /a}\n      member-facts:")],
        "which sends the second request before the first is answered",
    );
}

#[test]
fn consumer_only_with_producer_edits_is_refused() {
    let p = plugin("sequential-forward", "copy:");
    refused_once(
        &[(&p, "dispatch: sequential-forward", "dispatch: consumer-only"), (&p, &lines_from(&p, "      copy:", Some("      #")), "")],
        "no request is sent to the producer",
    );
}

#[test]
fn one_pointer_set_twice_is_refused() {
    let p = plugin("concurrent-rendezvous", "consumer-request:");
    let text = std::fs::read_to_string(tree("serving-connectors").join(&p)).unwrap();
    // The pointer both requests share, set in the consumer's request too.
    let both = text.split("both-requests:").nth(1).expect("both-requests");
    let line = both.lines().find(|l| l.trim_start().starts_with('/')).expect("a pointer").trim().to_string();
    let pointer = line.split(':').next().unwrap().to_string();
    refused_once(
        &[(&p, "      consumer-request:\n        set:\n", &format!("      consumer-request:\n        set:\n          {pointer}: {{literal: 0}}\n"))],
        "is set in both `both-requests` and `consumer-request`",
    );
}

#[test]
fn an_abort_with_no_call_is_refused() {
    let p = plugin("concurrent-rendezvous", "abort-consumer");
    refused_once(&[(&p, &lines_from(&p, "        call:", None), "")], "names no `call` to abort it with");
}

#[test]
fn an_absent_failure_policy_is_fail_consumer_and_reads() {
    let p = plugin("sequential-forward", "copy:");
    let out = check(laid(&[(&p, "      on-producer-failure: {then: fail-consumer}\n", "")]));
    assert_clean(&out);
}

#[test]
fn engine_state_with_no_protocol_names_the_key_it_wants() {
    // Nothing written, no plugin installed, and the engine lists no entry of
    // its own.
    let d = "deployments/chat-pd-connectors/deployment.yaml";
    let text = std::fs::read_to_string(tree("serving-connectors").join(d)).unwrap();
    let start = text.find("hand-offs:\n").expect("the written hand-off");
    let end = start + text[start..].find("route:").expect("the route after it");
    let root = laid(&[(d, &text[start..end], "")]);
    std::fs::remove_dir_all(root.join(PLUGINS)).unwrap();
    let out = check(&root);
    let rule = "serving/engine-state-with-no-protocol";
    assert_refused(&out, rule);
    assert!(out.stdout.contains("`protocol: kv/<connector>`"), "the fix names the key wanted:\n{}", out.stdout);
}

/// The walker fixture (`tests/trees/serving-walker`) with its answers on a
/// copy of the prompts' engine, `walk-engine-b`, written by `entry` (the
/// text that replaces its `kv/walk-connector` entry's dispatch and moves).
fn two_engines(entry: Option<(&str, &str)>) -> PathBuf {
    let dst = fresh("serving-walker-two");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-walker"), &dst);
    let mut b = std::fs::read_to_string(dst.join("engines/walk-engine.yaml")).unwrap().replace("walk-engine:1.0", "walk-engine-b:1.0");
    if let Some((from, to)) = entry {
        assert!(b.contains(from), "the fixture holds {from:?}");
        b = b.replacen(from, to, 1);
    }
    std::fs::write(dst.join("engines/walk-engine-b.yaml"), b).unwrap();
    let paired = dst.join("deployments/paired/deployment.yaml");
    let text = std::fs::read_to_string(&paired).unwrap();
    let writers = "  writers:\n    engine: walk-engine\n";
    assert!(text.contains(writers));
    std::fs::write(&paired, text.replacen(writers, "  writers:\n    engine: walk-engine-b\n", 1)).unwrap();
    dst
}

/// docs/102 §6.6: the walker makes one set of moves for both ends of a
/// hand-off. When the two ends' engines list the entry that carries it with
/// another dispatch (or other moves), it is refused, naming both records;
/// two alike entries are not.
///
/// Mutation, measured: `disagreeing_entries` in `serving/topology.rs` not
/// called fails this test (the check passes, and `pact walk` would make the
/// producer's moves on the consumer's request).
#[test]
fn two_ends_that_list_one_entry_unlike_are_refused() {
    let alike = check(two_engines(None));
    assert_eq!(alike.count(RULE), 0, "{}", alike.stdout);
    let unlike = check(two_engines(Some((
        "    dispatch: sequential-forward\n",
        "    dispatch: concurrent-rendezvous\n",
    ))));
    assert!(unlike.count(RULE) >= 1, "{}", unlike.stdout);
    assert!(
        unlike.stdout.contains("engines/walk-engine.yaml and engines/walk-engine-b.yaml") && unlike.stdout.contains("concurrent-rendezvous"),
        "{}",
        unlike.stdout
    );
    let other_moves = check(two_engines(Some(("        /ticket: {from-response: /ticket}\n", "        /other: {from-response: /ticket}\n"))));
    assert!(other_moves.count(RULE) >= 1, "{}", other_moves.stdout);
}
