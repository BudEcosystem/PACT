//! **A host's catalogue kind names its folder only inside its own folder**
//! (docs/101 §2, docs/102 §2; the Expansion Rule).
//!
//! `deployments/<d>/deployment.yaml`, `clusters/<c>/cluster.yaml`,
//! `engines/<e>/engine.yaml` and `packages/<p>/<v>/package.yaml` (with
//! `fixtures/<f>/deployment.yaml`) describe their folders. `engine` and
//! `package` are also fields an agent's tree may write as files of their own
//! — `program.engine`, `plugin.package` — so a stem that applied everywhere
//! read `programs/<p>/engine.yaml` as the program's own file, and the program
//! lost its description, determinism and fuel. The four are
//! `Policy::host_stems`, each counted only under its folder.
//!
//! Mutation, measured: put `engine` and `package` back in
//! `Policy::default().kind_stems` and the first two tests fail with
//! `schema/missing-field` at `engine.yaml:1:1` and `package.yaml:1:1`.

mod serving_support;

use serving_support::{assert_clean, check, check_with, copy_tree, fresh, repo};

#[test]
fn a_program_s_engine_written_as_its_own_file_is_the_program_s_engine() {
    let dst = fresh("engine-file");
    copy_tree(&repo().join("tests/trees/workflows-48-invoices"), &dst);
    let program = dst.join("programs/three-way-match/program.yaml");
    let text = std::fs::read_to_string(&program).unwrap();
    assert!(text.contains("engine: wasm\n"), "the fixture drifted");
    std::fs::write(&program, text.replacen("engine: wasm\n", "", 1)).unwrap();
    std::fs::write(dst.join("programs/three-way-match/engine.yaml"), "wasm\n").unwrap();
    let out = check(&dst);
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.count("schema/missing-field"), 0, "{}", out.stdout);
}

#[test]
fn a_plugin_s_package_written_as_its_own_file_is_the_plugin_s_package() {
    let dst = fresh("package-file");
    copy_tree(&repo().join("examples/plugin-desk"), &dst);
    let flat = dst.join("plugins/web-search.yaml");
    let text = std::fs::read_to_string(&flat).unwrap();
    let line = text.lines().find(|l| l.starts_with("package:")).expect("a package line").to_string();
    let folder = dst.join("plugins/web-search");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.yaml"), text.replacen(&format!("{line}\n"), "", 1)).unwrap();
    std::fs::write(folder.join("package.yaml"), format!("{}\n", line["package:".len()..].trim())).unwrap();
    std::fs::remove_file(&flat).unwrap();
    let out = check(&dst);
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.count("schema/missing-field"), 0, "{}", out.stdout);
}

#[test]
fn the_catalogue_s_own_folders_still_read_their_kind_files() {
    assert_clean(&check_with(&["--deny-warnings"], serving_support::example()));
}

#[test]
fn no_catalogue_stem_applies_outside_its_folder() {
    let policy = pact_loader::policy::Policy::default();
    for (stem, _, _) in &policy.host_stems {
        assert!(
            !policy.kind_stems.iter().any(|k| k == stem),
            "`{stem}` is a catalogue kind and must not describe every folder"
        );
        assert!(!policy.is_self_file_in(camino::Utf8Path::new("/w/programs/p"), stem));
    }
    assert!(policy.is_self_file_in(camino::Utf8Path::new("/c/engines/e"), "engine"));
    assert!(policy.is_self_file_in(camino::Utf8Path::new("/c/packages/p/2"), "package"));
    assert!(!policy.is_self_file_in(camino::Utf8Path::new("/w/plugins/p"), "package"));
}
