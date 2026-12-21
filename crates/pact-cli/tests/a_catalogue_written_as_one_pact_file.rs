//! **A host's catalogue written as one `.pact` file** (docs/102 §17.7, §17.9;
//! docs/101 §9).
//!
//! The language reader knows a catalogue: a file with a `catalogue` block is
//! one, and its `deployment`, `engine`, `cluster`, `package <name> <version>`
//! and `record <subject> <name>` blocks are filed where the catalogue's
//! folders put them. So:
//!
//! - `pact write <catalogue>` prints the whole catalogue as one `.pact` file;
//! - `pact build <file> --to <folder>` writes the folder back, and the folder,
//!   the file and the original load to one document (`pact_doc::digest`) and
//!   check the same, on `examples/serving`;
//! - a `.pact` file inside a catalogue folder is read and checked as its YAML
//!   would be, every mistake pointing at its own line;
//! - in a workspace, `deployment` keeps its meaning (refused as a machine in
//!   the tree, `a_machine_written_in_pact_language_is_refused.rs`) and the
//!   other catalogue blocks are `lang/a-catalogue-block-in-a-workspace`;
//! - every collection of the `catalog` group of `spec/schema.yaml` is a block
//!   (`pact_lang::CATALOGUE`), a folder of settings
//!   (`pact_lang::CATALOGUE_FOLDERS`) or a setting of `catalog.yaml`
//!   (`pact_lang::CATALOGUE_ROWS`): a collection added to the specification
//!   with none of the three fails here.
//!
//! Mutations, measured: in `crates/pact-lang/src/read.rs`, read every file as
//! a workspace whatever it says (ignore the `catalogue` block) and
//! `the_file_and_the_folder_built_from_it_are_the_catalogue`,
//! `the_folder_built_from_it_checks_as_the_original_does`,
//! `a_pact_file_inside_a_catalogue_folder_is_checked_as_its_yaml` and
//! `a_package_names_its_version_and_a_record_its_subject` fail (the blocks are
//! refused as a workspace's); in `crates/pact-lang/src/write.rs`, leave
//! `OWN_FILES` out of `catalogue_tree` and
//! `the_file_and_the_folder_built_from_it_are_the_catalogue` and
//! `the_folder_built_from_it_checks_as_the_original_does` fail (`probed:`
//! written by hand in `cluster.yaml`); drop the catalogue branch of
//! `write_cmd` and `pact_write_prints_the_catalogue_as_one_file` fails with
//! three others; drop the `lang/a-catalogue-block-in-a-workspace` branch and
//! `a_catalogue_block_in_a_workspace_is_refused` fails.

mod serving_support;

use std::path::{Path, PathBuf};

use camino::Utf8Path;
use serving_support::{assert_clean, check_with, copy_tree, example, fresh, repo, run_in};

/// The document the loader reads from `root`, as `pact check` starts from it,
/// and its digest.
fn loaded(root: &Path) -> String {
    let root = Utf8Path::from_path(root).unwrap();
    let mut diags = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(root).load(root, &mut diags);
    assert!(!diags.has_errors(), "{root}: {}", diags.render());
    pact_doc::digest(&node.expect("something loaded"))
}

/// `pact write examples/serving`, saved as `serving.pact` in a fresh folder.
fn written() -> PathBuf {
    let run = run_in(None, &["write", "examples/serving"]);
    assert!(run.ok(), "{}\n{}", run.stdout, run.stderr);
    let dir = fresh("catalogue-pact");
    let file = dir.join("serving.pact");
    std::fs::write(&file, &run.stdout).unwrap();
    file
}

/// `pact build <file> --to <fresh folder>`.
fn built(file: &Path) -> PathBuf {
    let to = fresh("catalogue-built").join("serving");
    let run = run_in(
        None,
        &[
            "build",
            &file.to_string_lossy(),
            "--to",
            &to.to_string_lossy(),
        ],
    );
    assert!(run.ok(), "{}\n{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("reads the same catalogue"),
        "{}",
        run.stdout
    );
    to
}

#[test]
fn pact_write_prints_the_catalogue_as_one_file() {
    let text = std::fs::read_to_string(written()).unwrap();
    assert!(
        text.starts_with("catalogue\n"),
        "{}",
        &text[..text.len().min(200)]
    );
    for header in [
        "\ncluster site-a\n",
        "\ndeployment chat-b-pd\n",
        "\nengine token-engine-a\n",
        "\npackage pd-split 2\n",
        "\nrecord scorers load\n",
    ] {
        assert!(text.contains(header), "no {header:?} block");
    }
    assert!(
        !text.contains("\nworkspace"),
        "a catalogue is not a workspace"
    );
}

#[test]
fn pact_write_is_the_same_twice() {
    let a = run_in(None, &["write", "examples/serving"]);
    let b = run_in(None, &["write", "examples/serving"]);
    assert_eq!(a.stdout, b.stdout);
}

/// The original folder, the one file, and the folder built from it are one
/// document.
#[test]
fn the_file_and_the_folder_built_from_it_are_the_catalogue() {
    let original = loaded(&example());
    let file = written();
    assert_eq!(loaded(file.parent().unwrap()), original, "the .pact file");
    let folder = built(&file);
    assert_eq!(loaded(&folder), original, "the folder built from it");
    for place in [
        "catalog.yaml",
        "engines/token-engine-a.yaml",
        "clusters/site-a/cluster.yaml",
        "clusters/site-a/probed.yaml",
        "deployments/chat-b-pd/deployment.yaml",
        "packages/pd-split/2/package.yaml",
        "packages/pd-split/2/fixtures/two-pools/deployment.yaml",
        "records/scorers/load.yaml",
        "measurements/chat-a.yaml",
    ] {
        assert!(folder.join(place).is_file(), "no {place}");
    }
}

/// And it checks as the original does: clean, warnings denied.
#[test]
fn the_folder_built_from_it_checks_as_the_original_does() {
    assert_clean(&check_with(&["--deny-warnings"], example()));
    let folder = built(&written());
    assert_clean(&check_with(&["--deny-warnings"], &folder));
}

/// One engine moved out of its YAML file into a `.pact` file at the top of
/// the catalogue: the same document, the same clean check — and a mistake
/// in it is refused at its own line.
#[test]
fn a_pact_file_inside_a_catalogue_folder_is_checked_as_its_yaml() {
    let text = std::fs::read_to_string(written()).unwrap();
    let start = text.find("\nengine token-engine-a\n").unwrap() + 1;
    let end = start + text[start..].find("\nengine token-engine-b\n").unwrap() + 1;
    let block = &text[start..end];
    let dir = fresh("catalogue-mixed");
    copy_tree(&example(), &dir);
    std::fs::remove_file(dir.join("engines/token-engine-a.yaml")).unwrap();
    std::fs::write(dir.join("engines.pact"), format!("catalogue\n\n{block}")).unwrap();
    assert_eq!(loaded(&dir), loaded(&example()));
    assert_clean(&check_with(&["--deny-warnings"], &dir));

    let wrong = block.replacen("  build:\n", "  bogus-field: 1\n  build:\n", 1);
    std::fs::write(dir.join("engines.pact"), format!("catalogue\n\n{wrong}")).unwrap();
    let said = check_with(&[], &dir);
    assert!(!said.ok, "{}", said.stdout);
    assert_eq!(said.count("schema/unknown-field"), 1, "{}", said.stdout);
    assert!(
        said.stdout.contains("engines.pact:"),
        "points at the .pact line:\n{}",
        said.stdout
    );
}

/// Inside a catalogue folder a `.pact` file needs no `catalogue` line: the
/// folder says what it is, so the same engine block alone loads to the same
/// document and checks clean.
///
/// Mutation, measured: the loader reading every `.pact` as a workspace's
/// (`pact_lang::read` in `Loader::read_file`) fails this test with
/// `lang/a-catalogue-block-in-a-workspace` at `engines.pact`.
#[test]
fn a_pact_file_in_a_catalogue_folder_needs_no_catalogue_line() {
    let text = std::fs::read_to_string(written()).unwrap();
    let start = text.find("\nengine token-engine-a\n").unwrap() + 1;
    let end = start + text[start..].find("\nengine token-engine-b\n").unwrap() + 1;
    let block = &text[start..end];
    let dir = fresh("catalogue-no-header");
    copy_tree(&example(), &dir);
    std::fs::remove_file(dir.join("engines/token-engine-a.yaml")).unwrap();
    std::fs::write(dir.join("engines.pact"), block).unwrap();
    assert_clean(&check_with(&["--deny-warnings"], &dir));
    assert_eq!(loaded(&dir), loaded(&example()));
}

/// A package is named and versioned on its line, a record by subject and
/// name; leaving either half out is refused where it is written.
#[test]
fn a_package_names_its_version_and_a_record_its_subject() {
    let dir = fresh("catalogue-headers");
    let file = dir.join("c.pact");
    std::fs::write(
        &file,
        "catalogue\n  version: 1\n\npackage pd-split\n  description: x\n",
    )
    .unwrap();
    let said = check_with(&[], &file);
    assert!(
        said.count("lang/a-block-with-no-name") == 1,
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("`package <name> <version>`"),
        "{}",
        said.stdout
    );
}

/// In a workspace, an engine is no block at all.
#[test]
fn a_catalogue_block_in_a_workspace_is_refused() {
    let dir = fresh("catalogue-in-a-workspace");
    let file = dir.join("desk.pact");
    std::fs::write(
        &file,
        "workspace \"A desk\"\n\nagent greeter\n  description: Says hello.\n  instructions: Greet whoever writes.\n\nengine token-engine-a\n  kind: released\n",
    )
    .unwrap();
    let said = check_with(&[], &file);
    assert!(!said.ok, "{}", said.stdout);
    assert_eq!(
        said.count("lang/a-catalogue-block-in-a-workspace"),
        1,
        "{}",
        said.stdout
    );
    assert!(
        said.stdout.contains("start it with a `catalogue` line"),
        "{}",
        said.stdout
    );
}

/// Every collection of the catalogue has a way to be written.
#[test]
fn every_catalogue_collection_has_a_header_word_or_a_place() {
    let spec = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut diags = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&spec, &mut diags);
    assert!(!diags.has_errors(), "{}", diags.render());
    let catalog = schema.group("catalog").expect("a catalog group");
    let mut placed: Vec<&str> = pact_lang::CATALOGUE.iter().map(|(_, c, _)| *c).collect();
    placed.extend(pact_lang::CATALOGUE_FOLDERS);
    placed.extend(pact_lang::CATALOGUE_ROWS);
    for field in &catalog.fields {
        let collection = matches!(
            &field.ty,
            pact_schema::Ty::MapOf(_) | pact_schema::Ty::Group(_)
        );
        if collection {
            assert!(
                placed.contains(&field.name.as_str()),
                "`{}:` is a collection of a host's catalogue, and pact_lang has no header word, \
                 folder or place in catalog.yaml for it",
                field.name
            );
        }
    }
}
