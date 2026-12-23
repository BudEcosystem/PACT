//! **Decisions and replica behaviour, checked** (docs/101 §4.10, §4.11i):
//! the static half of what the count lane keeps, in
//! `pact_loader::serving::decisions`.
//!
//! - `serving/an-alternative-that-was-chosen`: a value under
//!   `decided.<path>.instead-of` is the value written at `<path>`, or is
//!   named twice.
//! - `serving/an-alternative-without-a-reason`: its `because:` is blank.
//! - `serving/kept-asleep-with-no-way-to-sleep`: `kept-warm: {as: asleep}`
//!   on a pool whose engine lists no `memory.release`.
//! - `serving/sleeps-above-its-floor`: `sleeps-after` with `at-least` above 0.
//!
//! The fixture, `tests/trees/serving-laws` laid over the worked catalogue,
//! is clean; each test edits one line of it.
//!
//! Mutation, measured: drop `alternatives(m, diags)` from `check` and the
//! two alternative tests fail; drop `behaviour(cat, m, diags)` and the two
//! behaviour tests fail; make `same` compare text only and
//! `an_alternative_that_is_the_chosen_value_is_refused` fails on `2.0`.

mod support;

use pact_loader::serving::Checked;

const PD: &str = "deployments/chat-laws/deployment.yaml";

fn check(edits: &[(&str, &str, &str)]) -> Checked {
    support::checked(&support::overlay("serving-laws", edits))
}

fn rules(c: &Checked) -> Vec<String> {
    c.diags.items().iter().map(|d| d.rule.to_string()).collect()
}

#[test]
fn the_fixture_is_clean() {
    let c = check(&[]);
    assert!(c.diags.items().is_empty(), "{}", c.diags.render());
}

#[test]
fn an_alternative_that_is_the_chosen_value_is_refused() {
    for written in ["\"2\"", "\"2.0\""] {
        let c = check(&[(PD, "{value: \"4\", because: four devices", &format!("{{value: {written}, because: four devices"))]);
        assert!(rules(&c).contains(&"serving/an-alternative-that-was-chosen".to_string()), "{}", c.diags.render());
        assert!(c.diags.render().contains("is the value it writes there"), "{}", c.diags.render());
    }
    let twice = check(&[(PD, "{value: \"1\", because: one device", "{value: \"4\", because: one device")]);
    assert!(twice.diags.render().contains("names `4` twice"), "{}", twice.diags.render());
}

#[test]
fn an_alternative_without_a_reason_is_refused() {
    let c = check(&[(PD, "because: one device does not hold the model's weights", "because: \" \"")]);
    assert!(rules(&c).contains(&"serving/an-alternative-without-a-reason".to_string()), "{}", c.diags.render());
}

#[test]
fn members_kept_asleep_need_an_engine_that_can_sleep_them() {
    let c = check(&[(PD, "kept-warm: {count: 1, as: running}", "kept-warm: {count: 1, as: asleep}")]);
    assert!(rules(&c).contains(&"serving/kept-asleep-with-no-way-to-sleep".to_string()), "{}", c.diags.render());
    assert!(c.diags.render().contains("lists no `memory.release`"));
    // The engine record gains the verb: clean.
    let can = check(&[
        (PD, "kept-warm: {count: 1, as: running}", "kept-warm: {count: 1, as: asleep}"),
        (
            "engines/token-engine-b.yaml",
            "verbs:\n",
            "verbs:\n  memory.release:\n    source: \"the engine's manual, sleeping a member (illustrative)\"\n    needs-first: [idle]\n    if-pre-empted: abort-safe\n    on-lease-expiry: resume\n    reversible: yes\n",
        ),
    ]);
    assert!(!rules(&can).contains(&"serving/kept-asleep-with-no-way-to-sleep".to_string()), "{}", can.diags.render());
}

#[test]
fn a_pool_sleeps_only_from_a_floor_of_none() {
    let c = check(&[(PD, "      on-signal-loss: floor\n", "      on-signal-loss: floor\n      sleeps-after: 10m\n")]);
    assert!(rules(&c).contains(&"serving/sleeps-above-its-floor".to_string()), "{}", c.diags.render());
    let zero = check(&[
        (PD, "      on-signal-loss: floor\n", "      on-signal-loss: floor\n      sleeps-after: 10m\n"),
        (PD, "      at-least: 1\n      at-most: 8", "      at-least: 0\n      at-most: 8"),
    ]);
    assert!(!rules(&zero).contains(&"serving/sleeps-above-its-floor".to_string()), "{}", zero.diags.render());
}
