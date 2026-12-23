//! **A recompute the receiver cannot hold is refused** (docs/102 §6.2,
//! §17.10: the fit half of `serving/a-fallback-the-route-cannot-survive`).
//!
//! A hand-off that says `on-failure: recompute` has the receiving pool do the
//! producer's work again when what it carries does not arrive. Phase 1 held
//! the receiver to running that work (`can-run`); this holds it to holding
//! it: the weights of the producer's model, or of the part its work runs,
//! added to the receiver's own terms through `hardware::unit_fit`, must fit
//! one member of the receiving pool. Over is refused, naming what was added
//! and the whole budget; a figure written `unknown` decides nothing; a
//! receiver already over on its own is the unit rule's, and is not refused
//! twice.
//!
//! The fixture is `tests/trees/serving-deferrals-pictures`; each test moves
//! the decoders onto the class with 24 GB devices, lets them run the refining
//! work and has the hand-off between them say `on-failure: recompute`.
//!
//! Mutations, measured on `crates/pact-loader/src/serving/route.rs`: drop the
//! call to `can_hold` and `a_receiver_too_small_for_the_producers_weights_is_refused`
//! fails; drop the early return when the receiver is over on its own and
//! `a_receiver_over_on_its_own_is_refused_once` fails; say nothing when a
//! weight is `unknown` (return on `Verdict::Unknown` before the note) and
//! `a_weight_written_unknown_decides_nothing` fails; push the refusal without
//! `decide_on` and `a_baseline_receiver_reports_and_does_not_refuse` fails.

mod serving_support;

use serving_support::{assert_clean, assert_refused, check, edited_all};

const TREE: &str = "serving-deferrals-pictures";
const DEPLOYMENT: &str = "deployments/pictures/deployment.yaml";
const RULE: &str = "serving/a-fallback-the-route-cannot-survive";
const UNIT: &str = "loader/a-unit-that-cannot-hold-its-model";

const DECODERS: &str = "    can-run: [decode-image]\n    runs: [decode-image]\n    models: [picture-model-a]\n    unit: {devices-per-pod: 1}\n    runs-on:\n      devices: [{class: gpu-80g}]";

fn decoders_on(class: &str) -> String {
    format!(
        "    can-run: [decode-image, denoise]\n    runs: [decode-image]\n    models: [picture-model-a]\n    unit: {{devices-per-pod: 1}}\n    runs-on:\n      devices: [{{class: {class}}}]"
    )
}

fn on_failure(word: &str) -> String {
    format!("    over: [tcp]\n    on-failure: {word}\n")
}

/// The decoders on `class`, the hand-off saying `word`, and `more` changes.
fn recompute_on(class: &str, word: &str, more: &[(&str, &str, &str)]) -> String {
    let decoders = decoders_on(class);
    let failure = on_failure(word);
    let mut changes: Vec<(&str, &str, &str)> = vec![
        (DEPLOYMENT, DECODERS, decoders.as_str()),
        (DEPLOYMENT, "    over: [tcp]\n", failure.as_str()),
    ];
    changes.extend_from_slice(more);
    edited_all(TREE, &changes)
}

/// 12B parameters at 16 bits beside the decoder (80M at its own 8 bits) and
/// its working space: 27.1 GB against one 24 GB device.
#[test]
fn a_receiver_too_small_for_the_producers_weights_is_refused() {
    let said = check(recompute_on("gpu-24g", "recompute", &[]));
    assert_refused(&said, RULE);
    assert_eq!(said.count(RULE), 1, "{}", said.stdout);
    assert_eq!(said.count(UNIT), 0, "{}", said.stdout);
    for words in [
        "`on-failure: recompute` has 'decoders' do 'denoise' again",
        "cannot hold what that takes beside its own: weights of part 'denoiser' of 'picture-model-a' (12B at 16 bits)",
        "needs 27.1 GB of device memory on 'gpu-24g'",
        "one member has 24 GB",
        "or write `on-failure: fail`",
    ] {
        assert!(
            said.stdout.contains(words),
            "missing {words:?}:\n{}",
            said.stdout
        );
    }
}

/// The same recompute on 80 GB devices fits.
#[test]
fn a_receiver_that_holds_both_is_clean() {
    assert_clean(&check(recompute_on("gpu-80g", "recompute", &[])));
}

/// `on-failure: fail` asks nothing of the receiver.
#[test]
fn a_hand_off_that_fails_asks_nothing_of_the_receiver() {
    assert_clean(&check(recompute_on("gpu-24g", "fail", &[])));
}

/// The receiving pool's own format for the part counts: in eight bits the
/// refiner's weights are 12 GB, and the whole fits.
#[test]
fn the_receivers_own_format_for_the_part_is_what_it_holds() {
    let said = check(recompute_on(
        "gpu-24g",
        "recompute",
        &[(
            DEPLOYMENT,
            "parts: {decoder: fp8}",
            "parts: {decoder: fp8, denoiser: fp8}",
        )],
    ));
    assert!(said.count(RULE) == 0, "{}", said.stdout);
}

/// A refiner whose size is written `unknown` leaves the fit open: nothing is
/// refused under this rule, and a note says which figure was missing.
#[test]
fn a_weight_written_unknown_decides_nothing() {
    let said = check(recompute_on(
        "gpu-24g",
        "recompute",
        &[(
            "catalog.yaml",
            "          value: 12B\n",
            "          value: unknown\n",
        )],
    ));
    assert!(said.ok, "{}", said.stdout);
    assert_eq!(said.severity_of(RULE), Some("note"), "{}", said.stdout);
    assert!(
        said.stdout.contains(
            "weights of part 'denoiser' of 'picture-model-a' (size unknown) is `unknown`"
        ),
        "{}",
        said.stdout
    );
}

/// A receiver on a baseline record nobody has characterised: the refusal is
/// reported, not enforced.
#[test]
fn a_baseline_receiver_reports_and_does_not_refuse() {
    let said = check(recompute_on(
        "gpu-24g",
        "recompute",
        &[(
            "engines/picture-engine.yaml",
            "record-basis: exact",
            "record-basis: baseline",
        )],
    ));
    assert!(said.ok, "{}", said.stdout);
    assert_eq!(said.severity_of(RULE), Some("note"), "{}", said.stdout);
}

/// A receiver that cannot hold its own work is refused by the unit rule, and
/// not again here.
#[test]
fn a_receiver_over_on_its_own_is_refused_once() {
    let said = check(recompute_on(
        "gpu-24g",
        "recompute",
        &[(
            "clusters/site-c/cluster.yaml",
            "    memory: 24 GB\n",
            "    memory: 2 GB\n",
        )],
    ));
    assert_refused(&said, UNIT);
    assert_eq!(
        said.count(RULE),
        0,
        "one mistake, one message:\n{}",
        said.stdout
    );
}
