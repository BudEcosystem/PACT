//! **A catalogue's blocks are filed where its folders put them** (docs/102
//! §17.7, §17.9).
//!
//! A `.pact` file with a `catalogue` block — or one read as a catalogue's,
//! `read_in(…, Form::Catalogue)` — files `deployment <d>` under
//! `deployments`, `engine <e>` under `engines`, `cluster <c>` under
//! `clusters`, `package <p> <v>` under `packages.<p>.<v>` and `record <s> <n>`
//! under `records.<s>.<n>`, and the `catalogue` block's settings at the top.
//! In a workspace's file `deployment` is still an entry of `models:
//! {deployments: …}`. The printer reads its own text back, so an odd name is
//! quoted rather than lost, and the folder form keeps a collection whose
//! names are no file's in `catalog.yaml`.
//!
//! Mutations, measured: file a `package` block one name deep
//! (`add_root` in place of `add_nested`) and
//! `each_header_is_filed_where_the_folder_form_puts_it` fails; make
//! `says_it_is_a_catalogue` answer `false` and
//! `a_catalogue_block_makes_the_file_a_catalogue` fails; drop the quoting of
//! a name (`named`) from `catalogue_block` in `write.rs` and
//! `an_odd_name_is_quoted_and_comes_back` fails (the printer refuses rather
//! than print a file that reads back differently).

use camino::Utf8Path;
use pact_lang::{Form, read, read_in, write_catalogue};

const CATALOGUE: &str = "\
catalogue
  version: 1

deployment chat-a
  cluster: site-a

engine token-engine
  kind: released

cluster site-a
  sharing: [exclusive]

package pd-split 2
  description: Two pools.

record scorers load
  description: Load.
";

fn json(text: &str, form: Form) -> serde_json::Value {
    let parsed = read_in(text, Utf8Path::new("c.pact"), form);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    parsed.node.to_json()
}

#[test]
fn each_header_is_filed_where_the_folder_form_puts_it() {
    let doc = json(CATALOGUE, Form::Workspace);
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["deployments"]["chat-a"]["cluster"], "site-a");
    assert_eq!(doc["engines"]["token-engine"]["kind"], "released");
    assert_eq!(doc["clusters"]["site-a"]["sharing"][0], "exclusive");
    assert_eq!(
        doc["packages"]["pd-split"]["2"]["description"],
        "Two pools."
    );
    assert_eq!(doc["records"]["scorers"]["load"]["description"], "Load.");
    assert!(doc.get("models").is_none());
}

#[test]
fn a_catalogue_block_makes_the_file_a_catalogue() {
    assert!(pact_lang::says_it_is_a_catalogue(CATALOGUE));
    let doc = read(CATALOGUE, Utf8Path::new("c.pact")).node.to_json();
    assert_eq!(doc["deployments"]["chat-a"]["cluster"], "site-a");
}

#[test]
fn read_as_a_catalogue_a_file_needs_no_catalogue_block() {
    let doc = json("deployment chat-a\n  cluster: site-a\n", Form::Catalogue);
    assert_eq!(doc["deployments"]["chat-a"]["cluster"], "site-a");
}

#[test]
fn in_a_workspace_a_deployment_is_still_an_entry_of_models() {
    let doc = json("deployment chat-a\n  cluster: site-a\n", Form::Workspace);
    assert_eq!(doc["models"]["deployments"]["chat-a"]["cluster"], "site-a");
}

#[test]
fn a_package_version_written_twice_is_said_twice() {
    let parsed = read_in(
        "package p 1\n  description: a\n\npackage p 1\n  description: b\n",
        Utf8Path::new("c.pact"),
        Form::Catalogue,
    );
    assert!(
        parsed
            .diagnostics
            .iter()
            .any(|d| d.rule == "lang/said-twice"),
        "{:?}",
        parsed.diagnostics
    );
}

#[test]
fn an_odd_name_is_quoted_and_comes_back() {
    let doc = json(
        "catalogue\n\nrecord scorers \"a name, with a comma\"\n  description: Odd.\n",
        Form::Catalogue,
    );
    let node = read_in(
        "catalogue\n\nrecord scorers \"a name, with a comma\"\n  description: Odd.\n",
        Utf8Path::new("c.pact"),
        Form::Catalogue,
    )
    .node;
    let written = write_catalogue(&node).expect("printed");
    assert!(
        written
            .text
            .contains("record scorers \"a name, with a comma\""),
        "{}",
        written.text
    );
    assert_eq!(json(&written.text, Form::Catalogue), doc);
}

#[test]
fn a_name_that_is_no_files_stays_in_catalog_yaml() {
    let node = read_in(
        "catalogue\n  version: 1\n\nengine \"two words\"\n  kind: released\n\nengine plain\n  kind: released\n",
        Utf8Path::new("c.pact"),
        Form::Catalogue,
    )
    .node;
    let files = pact_lang::write::catalogue_tree(&node).expect("written");
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["catalog.yaml"], "{names:?}");
    assert!(files[0].1.contains("two words"), "{}", files[0].1);
}
