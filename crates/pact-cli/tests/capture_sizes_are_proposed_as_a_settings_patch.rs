//! **Capture sizes are proposed as a settings patch** (docs/102 §7.1 rows
//! L5–L6, §7.5's last table; plan §4.7).
//!
//! L6 is observed: a profile says which batch sizes an engine captured graphs
//! for and which it was seen to run at. The lever there is never a kernel
//! graph but the setting that asked for the graphs, so the capture-size
//! rewrite (`tests/trees/serving-step-loop/.laid-in/rewrites/capture-sizes.yaml`,
//! laid in) matches the L6 graphs node, applies when the observed 99th
//! percentile batch size is more than the largest size captured (a name held
//! against a name, nothing computed), binds the sizes seen, and produces a
//! patch **into the deployment**: `pools.<p>.settings.compile.capture-sizes`.
//! An L6 deployment patch is merged by the platform team
//! (`spec/serving-ir.yaml` `proposal-targets`), unless every path it writes
//! is decided `tuned` or `free`.
//!
//! Edge cases: a profile with no batch sizes gives no candidate (unknown
//! never holds — never a guess), and neither does one whose batches stay
//! within the largest size captured.
//!
//! Needs slice S3's `rewrite::enumerate` reading an observed attribute of
//! the matched node in a condition (requests-to-integration S7-R2) and S4's
//! `optimise::target_of`: **passes after integration**.
//!
//! Mutation, measured (after integration): binding `observed.batch-sizes.seen`
//! (a list) instead of `seen-as-text` fails the patch assertion (a pool's
//! settings are text); dropping `largest` from the graphs node's observed
//! attributes fails `the_graphs_node_proposes_the_sizes_it_ran_at` (the
//! condition reads nothing: unknown).

use std::path::{Path, PathBuf};

use camino::Utf8PathBuf;
use pact_ir::build::{Inputs, build};
use pact_ir::ir::Level;
use pact_ir::optimise::{MergedBy, target_of};
use pact_ir::rewrite::{Into as PatchInto, enumerate};
use serde_json::json;

const TREE: &str = "serving-step-loop";
const PROFILE: &str = ".profiles/afd-one.yaml";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    let mut entries: Vec<_> = std::fs::read_dir(src).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let to = dst.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

/// The worked catalogue with the tree and the rewrite laid in, in a folder
/// of its own.
fn laid(label: &str) -> Utf8PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-capture-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    copy_tree(&repo().join("examples/serving"), &dst);
    copy_tree(&repo().join("tests/trees").join(TREE), &dst);
    std::fs::create_dir_all(dst.join("rewrites")).unwrap();
    std::fs::copy(dst.join(".laid-in/rewrites/capture-sizes.yaml"), dst.join("rewrites/capture-sizes.yaml")).unwrap();
    Utf8PathBuf::from_path_buf(dst).unwrap()
}

/// The candidates on `afd-one`'s IR built with `profile` (its text).
fn candidates(label: &str, profile: &str) -> Vec<pact_ir::rewrite::Candidate> {
    let root = laid(label);
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let checked = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!checked.diags.has_errors(), "{}", checked.diags.render());
    let cat = checked.catalogue();
    let merged = pact_loader::serving::resolve::merged(&cat).into_iter().find(|m| m.name == "afd-one").unwrap();
    let rd = pact_loader::serving::resolved::resolve(&cat, &merged, None).unwrap_or_else(|d| panic!("{d:?}"));
    let p = pact_ir::profile::read(profile, PROFILE).unwrap_or_else(|d| panic!("{d:?}"));
    let mut inputs = Inputs::new(cat, &rd);
    inputs.profile = Some(&p);
    let ir = build(&inputs);
    enumerate(&ir, &checked.catalogue(), &[]).into_iter().filter(|c| c.rewrite == "capture-sizes").collect()
}

fn profile() -> String {
    std::fs::read_to_string(repo().join("tests/trees").join(TREE).join(PROFILE)).unwrap()
}

#[test]
fn the_graphs_node_proposes_the_sizes_it_ran_at() {
    let found = candidates("ran-at", &profile());
    assert_eq!(found.len(), 1, "{found:?}");
    let c = &found[0];
    assert_eq!(c.node, "afd-one#pool/servers/graphs");
    assert_eq!(c.level, Level::L6);
    assert_eq!(c.patch.into, PatchInto::Deployment);
    assert_eq!(c.patch.target, "afd-one");
    assert_eq!(
        c.patch.body,
        json!({"pools": {"servers": {"settings": {"compile.capture-sizes": "1, 2, 4, 6, 8, 12, 16, 24"}}}}),
        "a settings patch, the sizes as seen"
    );
    // An L6 patch into a deployment is the platform team's to merge.
    assert_eq!(target_of(Level::L6, PatchInto::Deployment), MergedBy::PlatformTeam);
}

#[test]
fn a_profile_with_no_batch_sizes_proposes_nothing() {
    let text = profile();
    let without: String = text.lines().filter(|l| !l.trim_start().starts_with("batch-sizes:")).map(|l| format!("{l}\n")).collect();
    assert_ne!(without, text);
    assert!(candidates("no-batches", &without).is_empty(), "never a guess");
}

#[test]
fn batches_within_the_largest_size_captured_propose_nothing() {
    let text = profile().replace("p99: 22", "p99: 8");
    assert!(candidates("within", &text).is_empty());
}
