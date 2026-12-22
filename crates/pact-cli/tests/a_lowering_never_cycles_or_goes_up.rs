//! **A lowering never cycles or goes up** (docs/102 §7.3: `realised-by`
//! links a node to the set that realises it at a lower level; plan §2.3, §5
//! "Cycles in lowering"; slice S1).
//!
//! Hand-built IRs (`pact_ir::testing::IrBuilder`) hold the structural
//! invariant to each case, whoever made the lowering: a cycle is refused
//! once (`ir/a-lowering-that-cycles`), at its first node; a lowering into
//! the same level, a higher one, or R is refused (`ir/a-lowering-that-goes-up`);
//! a lowering that skips a level down is not, when it records the level it
//! skips (`ir/a-skip-that-is-not-the-levels-between` otherwise). Every
//! lowering the builder makes for the worked catalogue goes strictly down.
//!
//! Mutations, measured (in `invariants/structure.rs`):
//! - comparing ranks (`from.rank() > to.rank()`) in place of
//!   `Level::lowers_to`: the same-level case is not refused, and every
//!   lowering onto nothing-ranked R counts as up — both the same-level test
//!   and the builder's test fail;
//! - the cycle search ignoring a node realised by itself: the self-loop
//!   assertion fails;
//! - reporting a cycle once per node of it: the "once" assertions fail.

mod pact_ir_support;
mod serving_support;

use pact_ir::invariants::structure;
use pact_ir::ir::{A_LOWERING_THAT_CYCLES, A_LOWERING_THAT_GOES_UP, A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN, Level, Lowering, Obligation};
use pact_ir::testing::IrBuilder;
use serving_support::example;

/// The refusals of the lowering relation's shape: cycles, a lowering that
/// goes up, and the levels a lowering skips (a node these hand-built IRs
/// leave unrealised is another invariant's, `ir/a-node-nothing-realises`).
fn rules(ir: &pact_ir::ir::Ir) -> Vec<&'static str> {
    structure::check(ir)
        .into_iter()
        .map(|r| r.rule)
        .filter(|r| [A_LOWERING_THAT_CYCLES, A_LOWERING_THAT_GOES_UP, A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN].contains(r))
        .collect()
}

fn count(rules: &[&str], rule: &str) -> usize {
    rules.iter().filter(|r| **r == rule).count()
}

fn three() -> IrBuilder {
    IrBuilder::new("d").node("d#route", Level::L2, "flow.then").node("d#work/w", Level::L3, "flow.ask").node("d#pool/p/unit", Level::L4, "actor.unit")
}

#[test]
fn a_downward_lowering_is_kept_and_may_skip_a_level() {
    let mut skip = Lowering::new("l3", "d#route", vec!["d#pool/p/unit".into()], Obligation::Approximate);
    skip.skipped = vec![Level::L3];
    let ir = three()
        .lower("l1", "d#route", &["d#work/w"], Obligation::Exact)
        .lower("l2", "d#work/w", &["d#pool/p/unit"], Obligation::Exact)
        .lowering_with(skip.clone())
        .build();
    assert!(rules(&ir).is_empty(), "{:#?}", structure::check(&ir));
    // A level skipped is recorded, never silent.
    skip.skipped.clear();
    let silent = three().lowering_with(skip).build();
    assert_eq!(rules(&silent), vec![A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN]);
}

#[test]
fn a_lowering_up_into_the_same_level_or_onto_r_is_refused() {
    let up = three().lower("up", "d#pool/p/unit", &["d#work/w"], Obligation::Exact).build();
    assert_eq!(rules(&up), vec![A_LOWERING_THAT_GOES_UP]);
    let same = three().node("d#work/v", Level::L3, "flow.ask").lower("same", "d#work/w", &["d#work/v"], Obligation::Exact).build();
    assert_eq!(rules(&same), vec![A_LOWERING_THAT_GOES_UP]);
    let onto_r = three().node("d#cluster/c", Level::R, "actor.location").lower("r", "d#work/w", &["d#cluster/c"], Obligation::Exact).build();
    assert_eq!(rules(&onto_r), vec![A_LOWERING_THAT_GOES_UP]);
    let refusal = &structure::check(&up)[0];
    assert_eq!(refusal.path.as_deref(), Some("up"), "said at the lowering");
}

#[test]
fn a_cycle_is_refused_once() {
    let ir = three()
        .lower("a", "d#route", &["d#work/w"], Obligation::Exact)
        .lower("b", "d#work/w", &["d#pool/p/unit"], Obligation::Exact)
        .lower("c", "d#pool/p/unit", &["d#route"], Obligation::Exact)
        .build();
    let said = rules(&ir);
    assert_eq!(count(&said, A_LOWERING_THAT_CYCLES), 1, "{said:?}");
    assert_eq!(count(&said, A_LOWERING_THAT_GOES_UP), 1, "the edge back up is itself refused");
    let cycle = structure::check(&ir).into_iter().find(|r| r.rule == A_LOWERING_THAT_CYCLES).unwrap();
    assert_eq!(cycle.path.as_deref(), Some("d#pool/p/unit"), "at the cycle's first node by id");

    let self_loop = three().lower("s", "d#work/w", &["d#work/w"], Obligation::Exact).build();
    let said = rules(&self_loop);
    assert_eq!(count(&said, A_LOWERING_THAT_CYCLES), 1, "{said:?}");

    // Two cycles, two refusals.
    let two = three()
        .node("d#work/v", Level::L3, "flow.ask")
        .lower("a", "d#route", &["d#work/w"], Obligation::Exact)
        .lower("b", "d#work/w", &["d#route"], Obligation::Exact)
        .lower("c", "d#work/v", &["d#pool/p/unit"], Obligation::Exact)
        .lower("d", "d#pool/p/unit", &["d#work/v"], Obligation::Exact)
        .build();
    assert_eq!(count(&rules(&two), A_LOWERING_THAT_CYCLES), 2);
}

#[test]
fn every_lowering_the_builder_makes_goes_down() {
    let c = pact_ir_support::checked(&example());
    let mut n = 0;
    for b in pact_ir_support::every(&c) {
        for l in &b.ir.lowerings {
            let from = b.ir.node(&l.from).unwrap().level;
            for t in &l.to {
                assert!(from.lowers_to(b.ir.node(t).unwrap().level), "{}: {} lowers {} into {t}", b.name, l.id, l.from);
                n += 1;
            }
        }
        assert!(structure::lowerings(&b.ir).is_empty(), "{}", b.name);
    }
    assert!(n > 20, "{n}");
}
