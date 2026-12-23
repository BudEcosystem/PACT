//! docs/102 §15 test 39 (§12 price 4; docs/101 §10 price 4; plan of phases
//! 5-6 D6, D7): the four run-time-rule fixtures — votes (`served-vote@1`),
//! answer extraction, a confidence threshold (`confidence-vote@1`) and a
//! width allocator — check and serve with no expression language. "Serve"
//! is everything PACT owns, and nothing runs: each checks with
//! `--deny-warnings`, compiles, renders on two targets, and is walked with
//! no refusal, every arithmetic in an operator pool or an engine plugin.
//! No field of the route's slots is typed as an expression, and arithmetic
//! on a `let` is refused. These are four fixtures, not the four §12 price 4
//! names: the price names confidence-cancelled voting, tree-search width
//! allocation, step-level speculation, and self-consistency with answer
//! extraction, and these split the last in two (votes, extraction) and leave
//! step-level speculation out — its shape is `draft-verify@1`'s and its
//! per-token accept rule is not built (plan D7). By the price's own rule the
//! scoped exception is therefore reopened, as `docs/25` AD-R15 (doc 102
//! §17.14); this test holds the four that do check and serve.
//!
//! Fixtures: `tests/trees/serving-pushdown` (standalone), whose packages are
//! byte copies of `examples/serving/packages/{served-vote,confidence-vote}`.
//!
//! Mutation, measured ("admit a closed grammar without a failing fixture"):
//! `pact_loader::serving::pushdown::slot` reading `let:` and whatever
//! follows as one `let` name admits `let:s*2` and fails
//! `arithmetic_on_a_let_is_refused`. A schema that typed a slot as a
//! comparison or a combine rule (`type: threshold`) would fail
//! `no_slot_of_a_route_is_typed_as_an_expression` by its assertion (not run).

mod serving_support;

use serving_support::*;

const FIXTURES: [&str; 4] = ["votes", "extraction", "confidence-threshold", "width-allocator"];
const TARGETS: [&str; 2] = ["lws", "kserve"];

fn deployment(name: &str) -> std::path::PathBuf {
    tree("serving-pushdown").join("deployments").join(name)
}

#[test]
fn the_catalogue_checks_with_deny_warnings() {
    assert_clean(&check_with(&["--deny-warnings"], tree("serving-pushdown")));
}

#[test]
fn each_fixture_compiles_and_renders_on_two_targets() {
    for d in FIXTURES {
        let c = compile(deployment(d));
        assert!(c.ok(), "{d} compiles:\n{}", c.stderr);
        for t in TARGETS {
            let r = render(deployment(d), &["--target", t]);
            assert!(r.ok(), "{d} renders on {t}:\n{}", r.stderr);
        }
    }
}

#[test]
fn each_fixture_is_walked_with_no_refusal() {
    for d in FIXTURES {
        let w = run_in(None, &["walk", &deployment(d).to_string_lossy(), "--json"]);
        assert!(w.ok(), "{d} walks:\n{}", w.stderr);
        let plan = w.json();
        assert_eq!(plan["refusals"], serde_json::json!([]), "{d}");
        let forks: Vec<&serde_json::Value> = plan["hops"].as_array().unwrap().iter().filter_map(|h| h.get("fork")).collect();
        assert_eq!(forks.len(), usize::from(d != "extraction"), "{d}: {forks:?}");
    }
    // What each rule is, in the plan: names, never numbers worked out.
    let w = run_in(None, &["walk", &deployment("confidence-threshold").to_string_lossy()]);
    assert!(w.stdout.contains("fork: trace started 8 at once, warm-up 2"), "{}", w.stdout);
    assert!(w.stdout.contains("let s = the answer of threshold on gauge (after-the-warmup)"), "{}", w.stdout);
    assert!(w.stdout.contains("stop: stop.confidence-below (/stop/confidence_below) set to let:s"), "{}", w.stdout);
    let w = run_in(None, &["walk", &deployment("width-allocator").to_string_lossy()]);
    assert!(w.stdout.contains("fork: attempt started let:w at once, warm-up 0"), "{}", w.stdout);
    assert!(w.stdout.contains("(before-the-fork)"), "{}", w.stdout);
    let w = run_in(None, &["walk", &deployment("votes").to_string_lossy()]);
    assert!(w.stdout.contains("join: until all-or-decided, decided by /pact/stage/decided"), "{}", w.stdout);
}

#[test]
fn the_trees_packages_are_the_examples() {
    for p in ["served-vote", "confidence-vote"] {
        let rel = format!("packages/{p}/1/package.yaml");
        let ours = std::fs::read_to_string(tree("serving-pushdown").join(&rel)).unwrap();
        let theirs = std::fs::read_to_string(example().join(&rel)).unwrap();
        assert_eq!(ours, theirs, "tests/trees/serving-pushdown/{rel} drifted from examples/serving/{rel}");
    }
}

#[test]
fn arithmetic_on_a_let_is_refused() {
    let path = edited("serving-pushdown", "packages/confidence-vote/1/package.yaml", "value: \"let:s\"", "value: \"let:s*2\"");
    assert_refused(&check(repinned(&path)), "serving/an-expression-in-a-route-value");
}

#[test]
fn no_slot_of_a_route_is_typed_as_an_expression() {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    for group in ["route", "route-edge", "fork", "join", "stop-rule"] {
        let g = schema.group(group).unwrap_or_else(|| panic!("no group {group}"));
        for f in &g.fields {
            assert!(
                !matches!(f.ty, pact_schema::Ty::Threshold | pact_schema::Ty::Comparand | pact_schema::Ty::CombineRule(_)),
                "{group}.{} is typed as an expression: {:?}",
                f.name,
                f.ty
            );
        }
    }
    for (group, field) in [("fork", "width"), ("fork", "warmup"), ("stop-rule", "setting"), ("stop-rule", "value")] {
        let f = schema.group(group).unwrap().fields.iter().find(|f| f.name == field).unwrap();
        assert_eq!(f.ty, pact_schema::Ty::Text, "{group}.{field}");
    }
    assert!(!schema.groups().any(|g| g.name.contains("expression")));
}
