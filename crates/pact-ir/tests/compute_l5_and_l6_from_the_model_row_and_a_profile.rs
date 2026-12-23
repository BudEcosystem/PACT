//! **L5 and L6, built from the model row and a profile** (docs/102 §7.1 rows
//! L5–L6; plan §4.7; `pact_ir::build` step 3, `build/compute.rs`).
//!
//! Held here, on the library, what `pact ir --profile` prints
//! (`crates/pact-cli/tests/l5_and_l6_are_observed_never_authored.rs`):
//!
//! - every pool's models give L5 nodes from the row alone — one per part of a
//!   model served as parts — and a profile adds what was observed;
//! - L6 nodes exist only where a profile observed them;
//! - a profile of another deployment is refused and read for nothing, and
//!   one naming a pool the deployment does not have is refused for it;
//! - the same inputs build the same IR, to the byte and the digest.
//!
//! Mutations, measured: building L5 per model instead of per part fails
//! `a_model_served_as_parts_has_one_l5_node_per_part`; reading a profile of
//! another deployment fails `a_profile_of_another_deployment_is_read_for_nothing`;
//! iterating the profile's pools without the deployment's check fails
//! `a_profiled_pool_the_deployment_does_not_have_is_refused`.

mod support;

use pact_ir::build::{Inputs, build};
use pact_ir::ir::{A_PROFILE_OF_ANOTHER_ENGINE, Ir, Level, Status};
use pact_ir::profile::{Profile, read};

const TREE: &str = "serving-step-loop";

fn profile(text: &str) -> Profile {
    read(text, "afd-one.yaml").unwrap_or_else(|d| panic!("{d:?}"))
}

fn tree_profile() -> String {
    std::fs::read_to_string(support::repo().join("tests/trees").join(TREE).join(".profiles/afd-one.yaml")).unwrap()
}

/// The IR of `name` in the step-loop tree, built with `profile`.
fn ir_with(name: &str, profile: Option<&Profile>) -> Ir {
    let c = support::checked(&support::overlay(TREE, &[]));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, lock) = support::compile(&c, name);
    let mut inputs = Inputs::new(c.catalogue(), &rd);
    inputs.lock = Some(&lock);
    inputs.profile = profile;
    build(&inputs)
}

#[test]
fn the_model_row_gives_l5_and_a_profile_gives_l6() {
    let without = ir_with("afd-one", None);
    assert_eq!(without.at_level(Level::L5).len(), 2);
    assert!(without.at_level(Level::L6).is_empty(), "no profile, nothing at L6");
    let p = profile(&tree_profile());
    let with = ir_with("afd-one", Some(&p));
    let l6: Vec<&str> = with.at_level(Level::L6).iter().map(|n| n.id.as_str()).collect();
    assert_eq!(l6, vec!["afd-one#pool/servers/graphs", "afd-one#pool/servers/kernel/k-0", "afd-one#pool/servers/kernel/k-1"]);
    assert!(with.at_level(Level::L5).iter().chain(with.at_level(Level::L6).iter()).all(|n| n.status == Status::Observed));
    let graphs = with.node("afd-one#pool/servers/graphs").unwrap();
    assert_eq!(graphs.attrs["observed"]["batch-sizes"]["seen-as-text"], "1, 2, 4, 6, 8, 12, 16, 24");
    assert_eq!(graphs.provenance.observed, Some(format!("observed:{}", p.name())), "a profile is named by what it says, never by its file");
    assert!(!graphs.provenance.observed.as_deref().unwrap_or_default().contains(".yaml"));
    assert!(with.refusals.iter().all(|r| r.rule != A_PROFILE_OF_ANOTHER_ENGINE));
}

#[test]
fn the_same_inputs_build_the_same_ir() {
    let p = profile(&tree_profile());
    let a = ir_with("afd-one", Some(&p));
    let b = ir_with("afd-one", Some(&p));
    assert_eq!(support::print(&a), support::print(&b));
    assert_eq!(a.digest(), b.digest());
}

#[test]
fn a_profile_of_another_deployment_is_read_for_nothing() {
    let p = profile(&tree_profile().replace("deployment: afd-one", "deployment: experts-elastic"));
    let ir = ir_with("afd-one", Some(&p));
    assert_eq!(ir.refusals.iter().filter(|r| r.rule == A_PROFILE_OF_ANOTHER_ENGINE).count(), 1);
    assert!(ir.at_level(Level::L6).is_empty());
    assert!(ir.at_level(Level::L5).iter().all(|n| n.provenance.observed.is_none()));
}

#[test]
fn a_profiled_pool_the_deployment_does_not_have_is_refused() {
    let p = profile(&tree_profile().replace("  servers:\n", "  nowhere:\n"));
    let ir = ir_with("afd-one", Some(&p));
    let refused: Vec<_> = ir.refusals.iter().filter(|r| r.rule == A_PROFILE_OF_ANOTHER_ENGINE).collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].path.as_deref(), Some("pools.nowhere"));
    assert!(ir.at_level(Level::L6).is_empty());
}

/// A model served as parts (`parts:` on its row) is computed as those parts:
/// one L5 node each, of the kind of work the part does.
#[test]
fn a_model_served_as_parts_has_one_l5_node_per_part() {
    let c = support::example();
    let ir = support::ir(&c, "picture");
    let mut kinds: Vec<(String, Option<String>)> =
        ir.at_level(Level::L5).iter().map(|n| (n.id.rsplit('/').next().unwrap_or_default().to_string(), n.kind.clone())).collect();
    kinds.sort();
    assert_eq!(
        kinds,
        vec![
            ("decoder".to_string(), Some("decode-image".to_string())),
            ("denoiser".to_string(), Some("denoise".to_string())),
            ("text-encoder".to_string(), Some("encode-prompt".to_string())),
        ]
    );
}
