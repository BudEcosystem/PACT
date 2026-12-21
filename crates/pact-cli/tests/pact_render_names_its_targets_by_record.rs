//! **`pact render`** (plan §7): a target is a render-target record of the
//! catalogue, its renderer the built-in one the record names. A target the
//! catalogue has no record for, and a record whose renderer is not built in,
//! are refused naming what there is; `main.rs` names no target.
//!
//! Mutations, measured (in `crates/pact-cli/src/serving/render.rs`): the
//! `cli/no-such-target` refusal skipped (the target dropped from the set):
//! `a_target_with_no_record_is_refused_naming_the_targets_there_are` fails;
//! the `cli/no-renderer-for-target` refusal dropped (the target skipped in
//! silence): `a_record_whose_renderer_is_not_built_in_is_refused` fails.

mod serving_support;

use serving_support::*;

#[test]
fn a_target_with_no_record_is_refused_naming_the_targets_there_are() {
    let copy = edited_example(&[]);
    std::fs::create_dir_all(format!("{copy}/records/render-targets")).unwrap();
    std::fs::write(
        format!("{copy}/records/render-targets/somewhere.yaml"),
        "description: A target for this test.\nrenderer: nothing-built-in\n",
    )
    .unwrap();
    let r = render(format!("{copy}/deployments/chat-a"), &["--target", "elsewhere"]);
    assert_eq!(r.code, 2, "{}", r.stderr);
    assert_eq!(r.count("cli/no-such-target"), 1);
    assert!(r.stderr.contains("somewhere"), "the targets there are are named:\n{}", r.stderr);
    assert!(r.stdout.is_empty());
}

#[test]
fn a_record_whose_renderer_is_not_built_in_is_refused() {
    let copy = edited_example(&[]);
    std::fs::create_dir_all(format!("{copy}/records/render-targets")).unwrap();
    std::fs::write(
        format!("{copy}/records/render-targets/somewhere.yaml"),
        "description: A target for this test.\nrenderer: nothing-built-in\n",
    )
    .unwrap();
    let r = render(format!("{copy}/deployments/chat-a"), &["--target", "somewhere"]);
    assert_eq!(r.code, 2, "{}", r.stderr);
    assert_eq!(r.count("cli/no-renderer-for-target"), 1, "{}", r.stderr);
    assert!(r.stderr.contains("nothing-built-in"));
}

#[test]
fn a_mode_that_is_not_one_and_a_render_with_no_target_are_refused() {
    let r = render("examples/serving/deployments/chat-a", &["--target", "x", "--mode", "sideways"]);
    assert_eq!(r.count("cli/no-such-mode"), 1, "{}", r.stderr);
    let r = render("examples/serving/deployments/chat-a", &[]);
    assert_eq!(r.count("cli/no-such-target"), 1, "{}", r.stderr);
    let r = render("examples/serving", &["--target", "x"]);
    assert_eq!(r.count("cli/render-needs-a-deployment"), 1, "{}", r.stderr);
}
