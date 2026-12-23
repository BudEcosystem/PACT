//! A route the walker cannot carry is refused (docs/102 §6.8 "a renderer
//! refuses a route the walker cannot carry", §10 "the walker lacks a control
//! kind a route needs").
//!
//! The route walker is fixed code with a versioned record: a walker build's
//! record (`records/gateways/<w>.yaml`) lists the members of each closed
//! kernel it carries (`kernel-members:`). `pact walk` holds the plan to every
//! such record of the catalogue — the route's control kinds (`sequence`,
//! `fork`, `width`, `join`, `until`, `loop`), each hop's dispatch member, the
//! value sources and minted kinds its requests are set from, its
//! producer-failure policies, the route's `api` — and refuses what a build
//! does not list, under `serving/a-route-the-walker-cannot-carry`, naming the
//! kernel, the member and the record. A catalogue that records no walker
//! build holds the plan to nothing.
//!
//! Mutation, measured: `carriable_with` returning nothing fails
//! `a_build_without_sequence_cannot_carry_a_hop` and the two after it;
//! reading the route's kinds off the hops alone (dropping `plan::kinds`)
//! fails `a_fork_with_a_width_and_a_join_with_an_until_need_four_kinds`.

mod serving_support;

use std::path::PathBuf;

use serving_support::*;

const RULE: &str = "serving/a-route-the-walker-cannot-carry";
const BUILD: &str = "records/gateways/walker-build.yaml";

fn laid(changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh("serving-walker");
    copy_tree(&example(), &dst);
    copy_tree(&tree("serving-walker"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst
}

fn walk(root: &std::path::Path, deployment: &str) -> Run {
    assert_clean(&check_with(&["--deny-warnings"], root));
    run_in(None, &["walk", &root.join("deployments").join(deployment).to_string_lossy()])
}

#[test]
fn a_build_that_lists_what_the_route_uses_carries_it() {
    let root = laid(&[]);
    for d in ["staged", "paired"] {
        let r = walk(&root, d);
        assert!(r.ok(), "{d}: {}", r.stderr);
        assert_eq!(r.count(RULE), 0, "{d}");
    }
}

#[test]
fn a_build_without_sequence_cannot_carry_a_hop() {
    let root = laid(&[(BUILD, "route: [sequence]", "route: []")]);
    let r = walk(&root, "staged");
    assert_eq!(r.code, 1);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
    assert!(r.stderr.contains("'sequence' of the `route` kernel"), "{}", r.stderr);
    assert!(r.stderr.contains("walker-build.yaml"), "the refusal names the record: {}", r.stderr);
}

#[test]
fn a_build_without_the_api_cannot_carry_the_route() {
    let root = laid(&[(BUILD, "apis: [chat, ", "apis: [")]);
    let r = walk(&root, "paired");
    assert_eq!(r.code, 1);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
    assert!(r.stderr.contains("'chat' of the `apis` kernel"), "{}", r.stderr);
}

#[test]
fn a_build_without_a_value_source_cannot_set_the_request() {
    let root = laid(&[(BUILD, "value-sources: [literal, from-response]", "value-sources: [literal]")]);
    let r = walk(&root, "paired");
    assert_eq!(r.code, 1);
    assert_eq!(r.count(RULE), 1, "{}", r.stderr);
    assert!(r.stderr.contains("'from-response' of the `value-sources` kernel"), "{}", r.stderr);
}

#[test]
fn a_fork_with_a_width_and_a_join_with_an_until_need_four_kinds() {
    let path = edited_all("serving-routes", &[]);
    let root = PathBuf::from(&path);
    std::fs::create_dir_all(root.join("records/gateways")).unwrap();
    std::fs::write(
        root.join(BUILD),
        "description: A walker build that carries a sequence of hops alone.\nbuild: {version: \"1.0\"}\nkernel-members:\n  route: [sequence]\n",
    )
    .unwrap();
    let r = walk(&root, "fork-a");
    assert_eq!(r.code, 1);
    for kind in ["fork", "width", "join", "until"] {
        assert!(r.stderr.contains(&format!("'{kind}' of the `route` kernel")), "{kind}: {}", r.stderr);
    }
    assert_eq!(r.count(RULE), 4, "{}", r.stderr);
}

#[test]
fn a_catalogue_that_records_no_walker_build_holds_the_route_to_nothing() {
    let r = run_in(None, &["walk", "examples/serving/deployments/chat-b-pd"]);
    assert!(r.ok(), "{}", r.stderr);
    assert_eq!(r.count(RULE), 0);
}
