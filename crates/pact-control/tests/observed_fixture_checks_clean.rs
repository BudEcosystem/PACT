//! **The live-change fixture checks clean** (plan §4.6, §10: every tree laid
//! over `examples/serving` stays clean).
//!
//! `tests/trees/serving-observed` — the deployments slice S6's tests copy
//! and change one line of per revision — laid over the worked catalogue,
//! loads with no error and no warning. The other S6 tests compile its
//! deployments without asking, so a rule that starts firing on the fixture
//! is reported here, by name, once.
//!
//! Mutation, measured: writing the readers' and writers' block sizes
//! differently in the fixture (`cache.block-size: "32"` on one pool) fails
//! this test with `serving/ports-that-do-not-meet`.

mod support;

use support::*;

#[test]
fn the_fixture_laid_over_the_worked_catalogue_is_clean() {
    let c = checked(&overlay("serving-observed", &[]));
    let said: Vec<String> = c.diags.items().iter().map(|d| format!("{} {}", d.rule, d.span.file)).collect();
    assert!(said.is_empty(), "{}", c.diags.render());
    for d in ["observed", "swap"] {
        let _ = compile(&c, d);
    }
}
